//! Vex Language Server (`vex lsp` / `vmm lsp`): JSON-RPC 2.0 over stdio built directly on
//! the compiler's index-based `AstPool`, `Sema` side tables, and `SpanIndex`.

use crate::ast::*;
use crate::binder::{CtxFieldInfo, FuncId, Item, Res, SelfKind, Sema};
use crate::diagnostics::Severity;
use crate::driver::{self, CompileConfig, LspAnalysis};
use crate::fmt::{self, FormatOptions, LineEdit};
use crate::lsp_imports::{ImportIndex, import_edit, unresolved_name};
use crate::lsp_index::{
    NodeRef, SpanIndex, SymbolTarget, compute_decl_span, definition_span, find_all_references,
    resolve_symbol_at,
};
use crate::span::{FileId, SourceFile, SourceMap, Span};
use crate::types::{Type, TypeId, TypePool};
use crate::vmm;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

pub struct AnalysisSnapshot {
    pub analysis: LspAnalysis,
    pub index: SpanIndex,
}

/// LSP workspace state holding open editor buffers, latest analysis snapshot, and query handlers.
#[derive(Default)]
pub struct WorkspaceState {
    pub root_dir: Option<PathBuf>,
    pub overlays: HashMap<PathBuf, String>,
    pub snapshot: Option<AnalysisSnapshot>,
    /// Last diagnostic payloads sent to the editor, including inactive-code hints.
    published_diagnostics: BTreeMap<String, Vec<Value>>,
    /// Public items of importable modules, for auto-import completion and quick fixes.
    pub imports: ImportIndex,
}

impl WorkspaceState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn read_file(&self, path: &Path) -> Option<String> {
        if let Some(text) = self.overlays.get(path) {
            return Some(text.clone());
        }
        if let Ok(canon) = std::fs::canonicalize(path)
            && let Some(text) = self.overlays.get(&canon)
        {
            return Some(text.clone());
        }
        std::fs::read_to_string(path).ok()
    }

    /// Re-runs the compiler frontend (`analyze_for_lsp`) using current in-memory document overlays.
    pub fn analyze_workspace(&mut self, active_file: Option<&Path>) {
        let search_start = active_file
            .and_then(|p| p.parent())
            .or(self.root_dir.as_deref())
            .unwrap_or(Path::new("."));

        let (entry, cfg) = if let Ok(proj_root) = vmm::find_project_root(search_start)
            && let Ok(proj) = vmm::resolve_project(&proj_root, false)
        {
            let mut cfg = vmm::make_compile_config(&proj, true);
            for overlay_path in self.overlays.keys() {
                if overlay_path != &proj.entry_file && !cfg.extra_roots.contains(overlay_path) {
                    cfg.extra_roots.push(overlay_path.clone());
                }
            }
            (proj.entry_file, cfg)
        } else if let Some(file) = active_file {
            let mut extra_roots = Vec::new();
            for k in self.overlays.keys() {
                if k != file {
                    extra_roots.push(k.clone());
                }
            }
            let cache_dir = None;
            let cfg = CompileConfig {
                test_mode: true,
                extra_roots,
                header_cache_dir: cache_dir,
                ..Default::default()
            };
            (file.to_path_buf(), cfg)
        } else if let Some(first_overlay) = self.overlays.keys().next().cloned() {
            let cfg = CompileConfig {
                test_mode: true,
                ..Default::default()
            };
            (first_overlay, cfg)
        } else {
            return;
        };

        let overlays = self.overlays.clone();
        let read_fn = move |p: &Path| -> Option<String> {
            if let Some(t) = overlays.get(p) {
                return Some(t.clone());
            }
            for (k, v) in &overlays {
                if paths_equivalent(k, p) {
                    return Some(v.clone());
                }
            }
            std::fs::read_to_string(p).ok()
        };

        let analysis = driver::analyze_for_lsp(&entry, &read_fn, &cfg);
        let index = SpanIndex::build(&analysis.ast);
        self.snapshot = Some(AnalysisSnapshot { analysis, index });
    }

    pub fn file_id_for_path(&self, path: &Path) -> Option<FileId> {
        let snap = self.snapshot.as_ref()?;
        let disp = path.display().to_string();
        if let Some(fid) = snap.analysis.sources.find_by_name(&disp) {
            return Some(fid);
        }
        for (i, f) in snap.analysis.sources.files.iter().enumerate() {
            if paths_equivalent(Path::new(&f.name), path) {
                return Some(FileId(i as u32));
            }
        }
        None
    }

    /// Collects LSP `publishDiagnostics` payloads keyed by file URI.
    pub fn collect_diagnostics(&self) -> BTreeMap<String, Vec<Value>> {
        let mut by_uri: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        for path in self.overlays.keys() {
            by_uri.entry(path_to_uri(path)).or_default();
        }
        let Some(snap) = &self.snapshot else {
            return by_uri;
        };
        let sources = &snap.analysis.sources;
        for f in &sources.files {
            if !f.name.is_empty() {
                by_uri.entry(path_to_uri(Path::new(&f.name))).or_default();
            }
        }
        for d in &snap.analysis.diags.list {
            let sf = sources.get(d.primary.file_id);
            let uri = path_to_uri(Path::new(&sf.name));
            let range = span_to_lsp_range(sources, d.primary);
            let severity = match d.severity {
                Severity::Error => 1,
                Severity::Warning => 2,
            };
            let mut msg = d.message.clone();
            if !d.primary_label.is_empty() && !msg.contains(&d.primary_label) {
                msg.push_str(&format!("\n{}", d.primary_label));
            }
            for note in &d.notes {
                msg.push_str(&format!("\nnote: {note}"));
            }
            if let Some(help) = &d.help {
                msg.push_str(&format!("\nhelp: {help}"));
            }
            let mut related = Vec::new();
            for (sec_span, sec_label) in &d.secondary {
                let sec_sf = sources.get(sec_span.file_id);
                related.push(json!({
                    "location": {
                        "uri": path_to_uri(Path::new(&sec_sf.name)),
                        "range": span_to_lsp_range(sources, *sec_span),
                    },
                    "message": sec_label,
                }));
            }
            let mut diag = json!({
                "range": range,
                "severity": severity,
                "code": d.code,
                "source": "vex",
                "message": msg,
                "relatedInformation": related,
            });
            if d.code == "W0006" {
                diag["tags"] = json!([1]); // Unnecessary
            }
            by_uri.entry(uri).or_default().push(diag);
        }
        // Code excluded by `@if`: a hint with the `Unnecessary` tag, which editors render greyed out.
        for r in &snap.analysis.inactive {
            let sf = sources.get(r.file_id);
            let span = Span { end: r.end.min(sf.text.len() as u32), ..*r };
            by_uri.entry(path_to_uri(Path::new(&sf.name))).or_default().push(json!({
                "range": span_to_lsp_range(sources, span),
                "severity": 4,
                "tags": [1],
                "source": "vex",
                "message": "code is inactive due to `@if` for the current target",
            }));
        }
        by_uri
    }

    pub fn hover(&self, path: &Path, line: u32, col_utf16: u32) -> Option<Value> {
        let snap = self.snapshot.as_ref()?;
        let fid = self.file_id_for_path(path)?;
        let sf = snap.analysis.sources.get(fid);
        let offset = sf.line_col_utf16_to_offset(line, col_utf16);
        let ast = &snap.analysis.ast;
        let sema = &snap.analysis.sema;

        if let Some((target, span)) = resolve_symbol_at(
            ast,
            sema,
            &snap.index,
            &snap.analysis.module_by_path,
            fid,
            offset,
        ) {
            let md = format_symbol_hover(ast, sema, &snap.analysis.summaries, &target);
            return Some(json!({
                "contents": { "kind": "markdown", "value": md },
                "range": span_to_lsp_range(&snap.analysis.sources, span),
            }));
        }

        let node = snap.index.query(fid, offset)?;
        match node {
            NodeRef::Expr(e) => {
                let ty = sema.ty(e);
                if ty == TypePool::ERROR {
                    return None;
                }
                let md = format!("```vex\n{}\n```", sema.type_name(ty));
                Some(json!({
                    "contents": { "kind": "markdown", "value": md },
                    "range": span_to_lsp_range(&snap.analysis.sources, ast.expr(e).span),
                }))
            }
            NodeRef::TypeExpr(te) => {
                let tid = *sema.type_expr_ty.get(&te)?;
                if tid == TypePool::ERROR {
                    return None;
                }
                let md = format!("```vex\n{}\n```", sema.type_name(tid));
                Some(json!({
                    "contents": { "kind": "markdown", "value": md },
                    "range": span_to_lsp_range(&snap.analysis.sources, ast.ty(te).span),
                }))
            }
            _ => None,
        }
    }

    pub fn definition(&self, path: &Path, line: u32, col_utf16: u32) -> Option<Value> {
        let snap = self.snapshot.as_ref()?;
        let fid = self.file_id_for_path(path)?;
        let sf = snap.analysis.sources.get(fid);
        let offset = sf.line_col_utf16_to_offset(line, col_utf16);
        let (target, _) = resolve_symbol_at(
            &snap.analysis.ast,
            &snap.analysis.sema,
            &snap.index,
            &snap.analysis.module_by_path,
            fid,
            offset,
        )?;
        let def_span = definition_span(
            &snap.analysis.ast,
            &snap.analysis.sema,
            &snap.analysis.module_files,
            &target,
        )?;
        Some(span_to_lsp_location(&snap.analysis.sources, def_span))
    }

    pub fn references(&self, path: &Path, line: u32, col_utf16: u32, include_decl: bool) -> Vec<Value> {
        let Some(snap) = &self.snapshot else {
            return Vec::new();
        };
        let Some(fid) = self.file_id_for_path(path) else {
            return Vec::new();
        };
        let sf = snap.analysis.sources.get(fid);
        let offset = sf.line_col_utf16_to_offset(line, col_utf16);
        let Some((target, _)) = resolve_symbol_at(
            &snap.analysis.ast,
            &snap.analysis.sema,
            &snap.index,
            &snap.analysis.module_by_path,
            fid,
            offset,
        ) else {
            return Vec::new();
        };
        let spans = find_all_references(
            &snap.analysis.ast,
            &snap.analysis.sema,
            &snap.analysis.module_files,
            &target,
            include_decl,
        );
        spans
            .into_iter()
            .map(|sp| span_to_lsp_location(&snap.analysis.sources, sp))
            .collect()
    }

    pub fn rename(&self, path: &Path, line: u32, col_utf16: u32, new_name: &str) -> Option<Value> {
        let snap = self.snapshot.as_ref()?;
        let fid = self.file_id_for_path(path)?;
        let sf = snap.analysis.sources.get(fid);
        let offset = sf.line_col_utf16_to_offset(line, col_utf16);
        let (target, _) = resolve_symbol_at(
            &snap.analysis.ast,
            &snap.analysis.sema,
            &snap.index,
            &snap.analysis.module_by_path,
            fid,
            offset,
        )?;
        if matches!(target, SymbolTarget::Module(_)) {
            return None;
        }
        let spans = find_all_references(
            &snap.analysis.ast,
            &snap.analysis.sema,
            &snap.analysis.module_files,
            &target,
            true,
        );
        if spans.is_empty() {
            return None;
        }
        let mut changes: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        for sp in spans {
            let file = snap.analysis.sources.get(sp.file_id);
            let uri = path_to_uri(Path::new(&file.name));
            changes.entry(uri).or_default().push(json!({
                "range": span_to_lsp_range(&snap.analysis.sources, sp),
                "newText": new_name,
            }));
        }
        Some(json!({ "changes": changes }))
    }

    pub fn completion(&self, path: &Path, line: u32, col_utf16: u32) -> Vec<Value> {
        let Some(snap) = &self.snapshot else {
            return Vec::new();
        };
        let Some(fid) = self.file_id_for_path(path) else {
            return Vec::new();
        };
        let sf = snap.analysis.sources.get(fid);
        let offset = sf.line_col_utf16_to_offset(line, col_utf16);
        let ast = &snap.analysis.ast;
        let sema = &snap.analysis.sema;
        let module_id = self.module_for_file(fid);

        // 0. Text-driven contexts the AST can't describe while being typed: `import a.b.`, `@name`, `@if(...)`.
        if let Some(items) = complete_import_path(&snap.analysis, sf, offset) {
            return items;
        }
        if let Some(items) = complete_at(sema, module_id, sf, offset, line, col_utf16) {
            return items;
        }
        if let Some(items) = complete_cfg(sf, offset) {
            return items;
        }

        // 1. Check for dot completion (`expr.`, `Enum.`, `mod.Enum.`, `Type<T>.`, or `...prefix`)
        if let Some(base_expr) = find_dot_receiver(ast, &snap.index, fid, offset, sf) {
            let items = complete_dot(ast, sema, module_id, base_expr);
            if !items.is_empty() {
                return items;
            }
        }
        if let Some(items) = complete_dot_by_text(ast, sema, module_id, fid, offset, sf) {
            return items;
        }

        // 2. Check if inside `StructName { ... }` literal in field-name position (Vex struct or C++ POD struct).
        // Works both when the literal parses and while incomplete (before `:` or `}` is typed), and falls
        // through to scope completion when the cursor is in a field value position (after `:`).
        if let Some(items) = complete_struct_lit(ast, sema, &snap.index, module_id, fid, offset, sf) {
            return items;
        }

        // 3. Scope completion: locals in current function, module items, built-in types & keywords
        let mut items = Vec::new();
        let mut seen = std::collections::HashSet::new();

        // Locals declared before `offset` in the enclosing function
        for l in &sema.locals {
            if l.span.file_id == fid && l.span.start <= offset && seen.insert(l.name.clone()) {
                items.push(json!({
                    "label": l.name,
                    "kind": 6, // Variable
                    "detail": format!("{}{}", if l.mutable { "mut " } else { "" }, sema.type_name(l.ty)),
                }));
            }
        }

        if let Some(mid) = module_id
            && let Some(m_items) = sema.module_items.get(mid.idx())
        {
            for (name, &it) in m_items {
                if !seen.insert(name.clone()) {
                    continue;
                }
                let (kind, detail) = match it {
                    Item::Func(f) => (3, format_func_sig(sema, f)),
                    Item::Struct(_) => (22, format!("struct {name}")),
                    Item::Enum(_) => (13, format!("enum {name}")),
                    Item::Distinct(d) => (22, format!("distinct {name} {}", sema.type_name(sema.distincts[&d].base))),
                    Item::Global(g) => (6, sema.type_name(sema.global(g).ty)),
                    Item::Module(m) => (9, format!("module {}", ast.module(m).dotted())),
                    Item::CNs(h) => (9, format!("@c_import(\"{}\")", sema.headers[h].header)),
                    Item::CppNs { header, .. } => (9, format!("@cpp_import(\"{}\")", sema.cpp_headers[header].header)),
                    Item::CppRecord { header, record } => (22, sema.cpp_headers[header].records[record].qualified_name.clone()),
                    Item::CppEnum { header, enum_idx } => (13, sema.cpp_headers[header].enums[enum_idx].qualified_name.clone()),
                    Item::Iface(_) => (8, format!("interface {name}")),
                    Item::Attr(_) => (22, format!("attribute {name}")),
                };
                items.push(with_doc(
                    json!({
                        "label": name,
                        "kind": kind,
                        "detail": detail,
                    }),
                    item_doc(ast, sema, it),
                ));
            }
        }

        // Auto-import: importable modules and public items of other modules (loaded or only on disk)
        // matching the typed word. Accepting one adds `import a.b;` or `import a.b.Item;` to the file.
        let before = &sf.text[..offset as usize];
        let word_start = before.rfind(|c: char| !is_ident_char(c)).map_or(0, |i| i + 1);
        let word = &before[word_start..];
        let after_dot = before[..word_start].ends_with('.');
        if !word.is_empty() && !after_dot && !word.starts_with(|c: char| c.is_ascii_digit()) {
            let current = module_id.map(|m| ast.module(m).dotted());
            let lower = word.to_ascii_lowercase();
            for c in self.imports.candidates(&snap.analysis, &self.overlays) {
                if current.as_deref() == Some(c.module.as_str()) || seen.contains(&c.name) || !c.name.to_ascii_lowercase().starts_with(&lower) {
                    continue;
                }
                let import_path = c.import_path();
                items.push(json!({
                    "label": c.name,
                    "kind": c.kind,
                    "detail": format!("import {import_path}"),
                    "labelDetails": { "description": c.module },
                    "sortText": format!("~{}", c.name),
                    "additionalTextEdits": [import_edit(&sf.text, &import_path)],
                }));
            }
        }

        for kw in [
            "int", "uint", "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "usize", "isize",
            "f32", "f64", "float", "double", "bool", "string", "void", "char", "Arena",
            "atomic", "Mutex", "Job", "Parallel", "MemoryOrder", "context", "ctx", "parallel", "reduce", "scope", "spawn",
            "mut", "pub", "var", "struct", "enum", "match", "if", "else", "while", "for", "in", "return",
            "break", "continue", "defer", "test", "assert", "assert_eq", "debug_assert", "static_assert",
            "panic", "try", "catch", "import", "module", "fn", "interface", "attribute", "as", "true", "false", "null",
            "self",
        ] {
            if seen.insert(kw.to_string()) {
                items.push(json!({
                    "label": kw,
                    "kind": 14, // Keyword
                }));
            }
        }
        items
    }

    /// Quick fixes for the diagnostics in a `textDocument/codeAction` request: "Import `X` from `a.b`" for
    /// every importable public item named like an unresolved type, value or function.
    pub fn code_actions(&self, path: &Path, params: &Value) -> Vec<Value> {
        let Some(snap) = &self.snapshot else { return Vec::new() };
        let Some(fid) = self.file_id_for_path(path) else { return Vec::new() };
        let text = &snap.analysis.sources.get(fid).text;
        let current = self.module_for_file(fid).map(|m| snap.analysis.ast.module(m).dotted());
        let uri = path_to_uri(path);
        let diags = params.pointer("/context/diagnostics").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut candidates = None;
        let mut actions = Vec::new();
        let mut offered = std::collections::HashSet::new();
        for d in diags {
            let code = d.get("code").and_then(Value::as_str).unwrap_or("");
            if code == "W0006"
                && let Some(line) = d.pointer("/range/start/line").and_then(Value::as_u64)
            {
                actions.push(json!({
                    "title": "Remove unused import",
                    "kind": "quickfix",
                    "diagnostics": [d.clone()],
                    "edit": {
                        "changes": {
                            uri.clone(): [{
                                "range": {
                                    "start": { "line": line, "character": 0 },
                                    "end": { "line": line + 1, "character": 0 },
                                },
                                "newText": "",
                            }]
                        }
                    },
                }));
                continue;
            }
            let message = d.get("message").and_then(Value::as_str).unwrap_or("");
            let Some(name) = unresolved_name(code, message) else { continue };
            let all = candidates.get_or_insert_with(|| self.imports.candidates(&snap.analysis, &self.overlays));
            for c in all.iter().filter(|c| c.name == name && current.as_deref() != Some(c.module.as_str())) {
                let import_path = c.import_path();
                if !offered.insert(import_path.clone()) {
                    continue;
                }
                let title = if c.is_module {
                    format!("Import module `{}`", c.module)
                } else {
                    format!("Import `{}` from `{}`", c.name, c.module)
                };
                actions.push(json!({
                    "title": title,
                    "kind": "quickfix",
                    "diagnostics": [d.clone()],
                    "edit": { "changes": { uri.clone(): [import_edit(text, &import_path)] } },
                }));
            }
        }
        if actions.len() == 1 {
            actions[0]["isPreferred"] = json!(true);
        }
        actions
    }

    /// Signature of the call around the cursor: from the parsed call when there is one, else from the text of a call
    /// still being typed (open_call_at + resolve_callee_text).
    pub fn signature_help(&self, path: &Path, line: u32, col_utf16: u32) -> Option<Value> {
        let snap = self.snapshot.as_ref()?;
        let fid = self.file_id_for_path(path)?;
        let sf = snap.analysis.sources.get(fid);
        let offset = sf.line_col_utf16_to_offset(line, col_utf16);
        let ast = &snap.analysis.ast;
        let sema = &snap.analysis.sema;

        // A call that parsed: resolution and argument spans come from the analysis.
        let stack = snap.index.query_stack(fid, offset);
        for node in stack {
            if let NodeRef::Expr(e) = node
                && let ExprKind::Call { callee, args, .. } = &ast.expr(e).kind
            {
                let (func_id, is_method) = if let Some(mc) = sema.method_calls.get(&e) {
                    (mc.func, true)
                } else if let Some(Res::Func(f)) = sema.expr_res.get(callee.idx()) {
                    (*f, false)
                } else {
                    continue;
                };
                let active = args.iter().filter(|&&a| offset > ast.expr(a).span.end).count();
                return Some(func_signature(ast, sema, func_id, is_method, active));
            }
        }

        // A call still being typed (`add(1, ` with no `)` yet) doesn't parse: find it in the text.
        let (callee, active) = open_call_at(&sf.text, offset as usize)?;
        let module_id = self.module_for_file(fid);
        match resolve_callee_text(sema, module_id, fid, offset, &callee)? {
            CalleeText::Func(f, is_method) => Some(func_signature(ast, sema, f, is_method, active)),
            CalleeText::C(cf) => {
                let parameters: Vec<Value> = cf.params.iter().map(|p| json!({ "label": p })).collect();
                let mut params = cf.params.join(", ");
                if cf.variadic {
                    params.push_str(if params.is_empty() { "..." } else { ", ..." });
                }
                let n = cf.params.len();
                Some(json!({
                    "signatures": [{ "label": format!("{} {}({params})", cf.ret, cf.name), "parameters": parameters }],
                    "activeSignature": 0,
                    "activeParameter": if cf.variadic { active.min(n) } else { active.min(n.saturating_sub(1)) },
                }))
            }
            CalleeText::Cpp(sigs) => {
                if sigs.is_empty() {
                    return None;
                }
                let active_sig = sigs
                    .iter()
                    .position(|s| s.variadic || active < s.params.len() || (active == 0 && s.params.is_empty()))
                    .unwrap_or(0);
                let chosen = &sigs[active_sig];
                let n = chosen.params.len();
                let signatures: Vec<Value> = sigs
                    .iter()
                    .map(|s| {
                        let parameters: Vec<Value> = s.params.iter().map(|p| json!({ "label": p })).collect();
                        json!({ "label": s.label, "parameters": parameters })
                    })
                    .collect();
                Some(json!({
                    "signatures": signatures,
                    "activeSignature": active_sig,
                    "activeParameter": if chosen.variadic { active.min(n) } else { active.min(n.saturating_sub(1)) },
                }))
            }
        }
    }

    pub fn document_symbols(&self, path: &Path) -> Vec<Value> {
        let Some(snap) = &self.snapshot else {
            return Vec::new();
        };
        let Some(fid) = self.file_id_for_path(path) else {
            return Vec::new();
        };
        let Some(mid) = self.module_for_file(fid) else {
            return Vec::new();
        };
        let ast = &snap.analysis.ast;
        let sema = &snap.analysis.sema;
        let sources = &snap.analysis.sources;

        let mut symbols = Vec::new();
        for &d in &ast.module(mid).decls {
            let decl = ast.decl(d);
            let Some(full_span) = compute_decl_span(ast, decl) else { continue };
            let full_range = span_to_lsp_range(sources, full_span);
            match &decl.kind {
                DeclKind::Func { owner, name, .. } => {
                    let detail = sema.decl_func.get(&d).map(|f| format_func_sig(sema, *f)).unwrap_or_default();
                    let sym_name = match owner {
                        Some(o) => format!("{}.{}", o.name, name.name),
                        None => name.name.clone(),
                    };
                    symbols.push(json!({
                        "name": sym_name,
                        "detail": detail,
                        "kind": 12, // Function
                        "range": full_range,
                        "selectionRange": span_to_lsp_range(sources, name.span),
                    }));
                }
                DeclKind::Struct { name, fields, .. } => {
                    let sinfo = sema.structs.get(&d);
                    let children: Vec<Value> = fields
                        .iter()
                        .map(|f| {
                            let fdetail = sinfo
                                .and_then(|s| s.fields.iter().find(|sf| sf.name == f.name.name))
                                .map(|sf| sema.type_name(sf.ty))
                                .unwrap_or_default();
                            let r = span_to_lsp_range(sources, f.name.span);
                            json!({
                                "name": f.name.name,
                                "detail": fdetail,
                                "kind": 8, // Field
                                "range": r,
                                "selectionRange": r,
                            })
                        })
                        .collect();
                    symbols.push(json!({
                        "name": name.name,
                        "kind": 23, // Struct
                        "range": full_range,
                        "selectionRange": span_to_lsp_range(sources, name.span),
                        "children": children,
                    }));
                }
                DeclKind::Interface { name, methods } => {
                    let children: Vec<Value> = methods
                        .iter()
                        .map(|m| {
                            json!({
                                "name": m.name.name,
                                "kind": 6, // Method
                                "range": span_to_lsp_range(sources, m.span),
                                "selectionRange": span_to_lsp_range(sources, m.name.span),
                            })
                        })
                        .collect();
                    symbols.push(json!({
                        "name": name.name,
                        "kind": 11, // Interface
                        "range": full_range,
                        "selectionRange": span_to_lsp_range(sources, name.span),
                        "children": children,
                    }));
                }
                DeclKind::Attribute { name, .. } => {
                    symbols.push(json!({
                        "name": name.name,
                        "detail": "attribute",
                        "kind": 23, // Struct
                        "range": full_range,
                        "selectionRange": span_to_lsp_range(sources, name.span),
                    }));
                }
                DeclKind::Enum { name, variants, .. } => {
                    let children: Vec<Value> = variants
                        .iter()
                        .map(|v| {
                            json!({
                                "name": v.name.name,
                                "kind": 22, // EnumMember
                                "range": span_to_lsp_range(sources, v.span),
                                "selectionRange": span_to_lsp_range(sources, v.name.span),
                            })
                        })
                        .collect();
                    symbols.push(json!({
                        "name": name.name,
                        "kind": 10, // Enum
                        "range": full_range,
                        "selectionRange": span_to_lsp_range(sources, name.span),
                        "children": children,
                    }));
                }
                DeclKind::Global { binding, .. } => {
                    let detail = sema
                        .decl_global
                        .get(&d)
                        .map(|g| sema.type_name(sema.global(*g).ty))
                        .unwrap_or_default();
                    symbols.push(json!({
                        "name": binding.name.name,
                        "detail": detail,
                        "kind": 13, // Variable
                        "range": full_range,
                        "selectionRange": span_to_lsp_range(sources, binding.name.span),
                    }));
                }
                DeclKind::Test { name, .. } => {
                    symbols.push(json!({
                        "name": format!("test \"{name}\""),
                        "kind": 12,
                        "range": full_range,
                        "selectionRange": full_range,
                    }));
                }
                _ => {}
            }
        }
        symbols
    }

    pub fn workspace_symbols(&self, query: &str) -> Vec<Value> {
        let Some(snap) = &self.snapshot else {
            return Vec::new();
        };
        let ast = &snap.analysis.ast;
        let sema = &snap.analysis.sema;
        let sources = &snap.analysis.sources;
        let q = query.to_lowercase();
        let mut out = Vec::new();

        for (mi, module) in ast.modules.iter().enumerate() {
            let mod_name = module.dotted();
            for &d in &module.decls {
                let decl = ast.decl(d);
                let Some((name, kind, span)) = (match &decl.kind {
                    DeclKind::Func { owner, name, .. } => {
                        let sym_name = match owner {
                            Some(o) => format!("{}.{}", o.name, name.name),
                            None => name.name.clone(),
                        };
                        Some((sym_name, 12, name.span))
                    }
                    DeclKind::Struct { name, .. } => Some((name.name.clone(), 23, name.span)),
                    DeclKind::Enum { name, .. } => Some((name.name.clone(), 10, name.span)),
                    DeclKind::Global { binding, .. } => Some((binding.name.name.clone(), 13, binding.name.span)),
                    _ => None,
                }) else {
                    continue;
                };
                let _ = (mi, sema);
                if q.is_empty() || name.to_lowercase().contains(&q) {
                    out.push(json!({
                        "name": name,
                        "kind": kind,
                        "containerName": mod_name,
                        "location": span_to_lsp_location(sources, span),
                    }));
                }
            }
        }
        out
    }

    pub fn code_lenses(&self, path: &Path) -> Vec<Value> {
        let Some(snap) = &self.snapshot else {
            return Vec::new();
        };
        let Some(fid) = self.file_id_for_path(path) else {
            return Vec::new();
        };
        let Some(mid) = self.module_for_file(fid) else {
            return Vec::new();
        };
        let ast = &snap.analysis.ast;
        let sources = &snap.analysis.sources;
        let mut lenses = Vec::new();

        for &d in &ast.module(mid).decls {
            let decl = ast.decl(d);
            match &decl.kind {
                DeclKind::Func { name, .. } if name.name == "main" => {
                    lenses.push(json!({
                        "range": span_to_lsp_range(sources, name.span),
                        "command": {
                            "title": "▶ Run main",
                            "command": "vex.runMain",
                            "arguments": [path.display().to_string()],
                        }
                    }));
                }
                DeclKind::Test { name, body, .. } => {
                    let span = compute_decl_span(ast, decl).unwrap_or_else(|| ast.stmt(*body).span);
                    let line_span = Span { end: span.start, ..span };
                    lenses.push(json!({
                        "range": span_to_lsp_range(sources, line_span),
                        "command": {
                            "title": "▶ Run Test",
                            "command": "vex.runTest",
                            "arguments": [path.display().to_string(), name],
                        }
                    }));
                }
                _ => {}
            }
        }
        lenses
    }

    /// Handles textDocument/formatting for an open overlay or on-disk Vex file.
    pub fn format_document(&self, path: &Path, options: FormatOptions) -> Vec<Value> {
        let Some(text) = self.read_file(path) else {
            return Vec::new();
        };
        let formatted = fmt::format_source(&text, options);
        if formatted == text {
            return Vec::new();
        }
        let (end_line, end_col) = fmt::full_document_end(&text);
        vec![json!({
            "range": {
                "start": { "line": 0, "character": 0 },
                "end": { "line": end_line, "character": end_col },
            },
            "newText": formatted,
        })]
    }

    /// Handles textDocument/rangeFormatting for a Vex file.
    pub fn format_range(&self, path: &Path, start_line: u32, end_line: u32, options: FormatOptions) -> Vec<Value> {
        let Some(text) = self.read_file(path) else {
            return Vec::new();
        };
        let edits = fmt::format_range(&text, start_line, end_line, options);
        line_edits_to_lsp(&text, edits)
    }

    /// Handles textDocument/onTypeFormatting for trigger characters such as }, \n, and ;.
    pub fn format_on_type(&self, path: &Path, line: u32, ch: &str, options: FormatOptions) -> Vec<Value> {
        let Some(text) = self.read_file(path) else {
            return Vec::new();
        };
        let edits = fmt::format_on_type(&text, line, ch, options);
        line_edits_to_lsp(&text, edits)
    }

    fn module_for_file(&self, fid: FileId) -> Option<ModuleId> {
        let snap = self.snapshot.as_ref()?;
        for (&mid, &(mfid, _)) in &snap.analysis.module_files {
            if mfid == fid {
                return Some(mid);
            }
        }
        for (mi, m) in snap.analysis.ast.modules.iter().enumerate() {
            if m.path.first().map(|i| i.span.file_id) == Some(fid) {
                return Some(ModuleId(mi as u32));
            }
        }
        None
    }
}

/// The text of the current line up to `offset`.
fn line_prefix(sf: &SourceFile, offset: u32) -> Option<&str> {
    let before = sf.text.get(..offset as usize)?;
    Some(&before[before.rfind('\n').map_or(0, |i| i + 1)..])
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// `import a.b.<cursor>` (also after `pub` or an `@if(...)` guard): the modules and directories that can
/// follow the typed path, or the public items of the module it names.
fn complete_import_path(analysis: &LspAnalysis, sf: &SourceFile, offset: u32) -> Option<Vec<Value>> {
    let line = line_prefix(sf, offset)?;
    let idx = line.rfind("import")?;
    let lead = line[..idx].trim();
    let lead_ok = lead.is_empty() || lead == "pub" || (lead.starts_with("@if") && lead.ends_with(')')) || lead.ends_with("pub");
    let rest = &line[idx + "import".len()..];
    if !lead_ok || !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let path = rest.trim_start();
    if !path.chars().all(|c| is_ident_char(c) || c == '.') {
        return None;
    }
    let mut parents: Vec<&str> = path.split('.').collect();
    parents.pop(); // the segment being typed
    if parents.iter().any(|p| p.is_empty()) {
        return None;
    }

    let mut items = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut push_module = |items: &mut Vec<Value>, name: &str, detail: String| {
        if seen.insert(name.to_string()) {
            items.push(json!({ "label": name, "kind": 9, "detail": detail }));
        }
    };

    // The module the path already names: its public items (`import game.math.Vec2;`) and `*`.
    let dotted = parents.join(".");
    if !parents.is_empty()
        && let Some(&mid) = analysis.module_by_path.get(&dotted)
    {
        items.extend(module_pub_items(&analysis.ast, &analysis.sema, mid));
        items.push(json!({ "label": "*", "kind": 14, "detail": format!("every public item of {dotted}") }));
    }

    // Modules already loaded by this program.
    for key in analysis.module_by_path.keys() {
        let segs: Vec<&str> = key.split('.').collect();
        if segs.len() > parents.len() && segs[..parents.len()] == parents[..] {
            let next = segs[parents.len()];
            let prefix = segs[..=parents.len()].join(".");
            push_module(&mut items, next, format!("module {prefix}"));
        }
    }

    // Modules on disk that aren't imported yet: dependency roots, the package itself, the entry's directory.
    let mut dirs: Vec<(PathBuf, bool)> = Vec::new(); // (dir, is a package root: hide lib.vx)
    match parents.first() {
        None => {
            let mut pkgs: Vec<_> = analysis.package_roots.keys().collect();
            pkgs.sort();
            for name in pkgs {
                push_module(&mut items, name, format!("package {name}"));
            }
            if let Some(name) = &analysis.package_name {
                push_module(&mut items, name, format!("package {name} (this package)"));
            }
            dirs.push((analysis.root_dir.clone(), true));
        }
        Some(first) => {
            if let Some(root) = analysis.package_roots.get(*first) {
                dirs.push((parents[1..].iter().fold(root.clone(), |d, s| d.join(s)), parents.len() == 1));
            }
            if analysis.package_name.as_deref() == Some(*first) {
                dirs.push((parents[1..].iter().fold(analysis.root_dir.clone(), |d, s| d.join(s)), parents.len() == 1));
            }
            dirs.push((parents.iter().fold(analysis.root_dir.clone(), |d, s| d.join(s)), false));
        }
    }
    for (dir, is_pkg_root) in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut found: Vec<(String, bool)> = Vec::new();
        for e in entries.flatten() {
            let p = e.path();
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
            if name.starts_with('.') {
                continue;
            }
            if p.is_dir() {
                let has_vx = std::fs::read_dir(&p)
                    .map(|rd| rd.flatten().any(|c| c.path().is_dir() || c.path().extension().is_some_and(|x| x == "vx")))
                    .unwrap_or(false);
                if has_vx && name.chars().all(is_ident_char) {
                    found.push((name.to_string(), true));
                }
            } else if let Some(stem) = name.strip_suffix(".vx")
                && stem.chars().all(is_ident_char)
                && !(is_pkg_root && (stem == "lib" || stem == "main"))
            {
                found.push((stem.to_string(), false));
            }
        }
        found.sort();
        for (name, is_dir) in found {
            let full = if dotted.is_empty() { name.clone() } else { format!("{dotted}.{name}") };
            push_module(&mut items, &name, if is_dir { format!("{full}.*") } else { format!("module {full}") });
        }
    }
    Some(items)
}

/// `@<cursor>`: compile-time builtins, directives (`@c_import`, `@if`, `@else`) and attributes in scope.
/// Item/statement position (only whitespace, `pub` or `}` before the `@`) offers directives and
/// attributes; expression position offers the expression builtins.
fn complete_at(sema: &Sema, module_id: Option<ModuleId>, sf: &SourceFile, offset: u32, line_no: u32, col_utf16: u32) -> Option<Vec<Value>> {
    let line = line_prefix(sf, offset)?;
    let word = line.trim_end_matches(is_ident_char);
    let typed = (line.len() - word.len()) as u32; // ASCII identifier chars: bytes == UTF-16 units
    let before_at = word.strip_suffix('@')?;
    // Replace exactly the identifier after `@`, whatever the editor's word pattern says about `@`.
    let range = json!({
        "start": { "line": line_no, "character": col_utf16.saturating_sub(typed) },
        "end": { "line": line_no, "character": col_utf16 },
    });
    let lead = before_at.trim();
    let item_pos = lead.is_empty()
        || lead == "pub"
        || lead.ends_with('}')
        || lead.ends_with(';')
        || lead.ends_with('{')
        || (lead.starts_with('@') && lead.ends_with(')'));
    let after_brace = lead.ends_with('}');

    // (label, snippet, detail, documentation)
    let directives: &[(&str, &str, &str, &str)] = &[
        ("c_import", "c_import(\"${1:header.h}\") as ${2:c};", "@c_import(\"header.h\") as name;", "Import a C header; its items are reached as `name.item`."),
        ("cpp_import", "cpp_import(\"${1:header.hpp}\") as ${2:cpp};", "@cpp_import(\"header.hpp\") as name;", "Import a C++ header; its namespaces, classes, functions and enums are reached as `name.item`."),
        ("if", "if(${1:target.os == \"linux\"})", "@if(cond)", "Conditional compilation of an item, a `{ }` group, a statement or a whole module."),
        ("else", "else", "@else", "Alternative branch of an `@if` (chain with `@else @if(...)`)."),
    ];
    let builtin_attrs: &[(&str, &str, &str, &str)] = &[
        ("borrow", "borrow", "@borrow", "Marks a method as returning a pointer or slice borrowed from its receiver (cannot be stored, returned, or used after mutating the receiver; E0595)."),
        ("view", "view", "@view", "Marks a method as returning a buffer view borrowed from its receiver (may be kept in a local in the owner's block, invalidated by mutations; E0595)."),
        ("consumes", "consumes", "@consumes(\"param\")", "Marks a function as freeing a parameter (the first one, or the one named): the caller's local passed there must not be used afterwards in the same block (E0589)."),
        ("noescape", "noescape", "@noescape(\"param\", ...)", "Pins that the named parameters (or all) are never stored anywhere long-lived; a body that stores one is E0590, so callers may keep passing stack or arena memory."),
        ("escapes", "escapes", "@escapes(\"param\", ...)", "Pins that the named parameters (or all) may be stored somewhere long-lived, whatever the body does today; callers must pass memory that outlives them (E0597)."),
        ("auto_pad", "auto_pad", "@auto_pad", "Aligns a struct and its `Vec2`/`Vec3`/`Vec4`/`Mat3`/`Mat4` fields to GPU `std140`/`std430` layout rules."),
    ];
    let builtins: &[(&str, &str, &str, &str)] = &[
        ("sizeof", "sizeof(${1:T})", "@sizeof(T) usize", "Size of a type in bytes (compile-time constant)."),
        ("alignof", "alignof(${1:T})", "@alignof(T) usize", "Alignment of a type in bytes (compile-time constant)."),
        ("slice", "slice(${1:ptr}, ${2:len})", "@slice(ptr, len) T[]", "View `len` elements starting at a pointer as a slice."),
        ("embed", "embed(\"${1:file}\")", "@embed(\"file\") u8[]", "Embed a file's bytes at compile time."),
        ("embed_dir", "embed_dir(\"${1:dir}\")", "@embed_dir(\"dir\")", "Embed every file of a directory at compile time."),
        ("collect", "collect(${1:Attr})", "@collect(Attr)", "Every item tagged with a `for fn` / `for struct` attribute."),
        ("fields", "fields(${1:T})", "@fields(T) / @fields(T, Attr)", "Compile-time field list of a struct, optionally filtered by attribute."),
        ("schema", "schema(${1:T})", "@schema(T) / @schema(T, Attrs...) Schema", "Recursive compile-time type description of `T` (nested structs, arrays, slices, enums)."),
    ];

    let mut items = Vec::new();
    let add = |items: &mut Vec<Value>, (label, snippet, detail, doc): (&str, &str, &str, &str)| {
        items.push(json!({
            "label": format!("@{label}"),
            "filterText": label,
            "kind": 14, // Keyword
            "detail": detail,
            "documentation": { "kind": "markdown", "value": doc },
            "textEdit": { "range": range, "newText": snippet },
            "insertTextFormat": 2, // Snippet
        }));
    };
    if item_pos {
        for &d in directives {
            if d.0 != "else" || after_brace {
                add(&mut items, d);
            }
        }
        for &a in builtin_attrs {
            add(&mut items, a);
        }
        if let Some(mid) = module_id
            && let Some(m_items) = sema.module_items.get(mid.idx())
        {
            let mut attrs: Vec<_> = m_items.iter().filter(|(_, it)| matches!(it, Item::Attr(_))).map(|(n, _)| n).collect();
            attrs.sort();
            for name in attrs {
                items.push(json!({
                    "label": format!("@{name}"),
                    "filterText": name,
                    "textEdit": { "range": range, "newText": name },
                    "kind": 22,
                    "detail": format!("attribute {name}"),
                }));
            }
        }
    }
    for &b in builtins {
        add(&mut items, b);
    }
    Some(items)
}

/// Inside `@if( ... )`: the condition vocabulary (`target.*`, `build.*`, `feature("..")`, `define("..")`).
fn complete_cfg(sf: &SourceFile, offset: u32) -> Option<Vec<Value>> {
    let line = line_prefix(sf, offset)?;
    let open = line.rfind("@if(")?;
    let inside = &line[open + 4..];
    let mut depth = 1i32;
    for c in inside.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return None;
        }
    }
    let word_start = inside.trim_end_matches(is_ident_char);
    let field = |label: &str, detail: &str| json!({ "label": label, "kind": 5, "detail": detail });
    if let Some(recv) = word_start.strip_suffix('.') {
        let recv = &recv[recv.trim_end_matches(is_ident_char).len()..];
        return match recv {
            "target" => Some(vec![
                field("os", "string: \"linux\", \"windows\", \"macos\", \"freebsd\", \"wasi\", …"),
                field("arch", "string: \"x86_64\", \"aarch64\", \"riscv64\", \"wasm32\", …"),
                field("abi", "string: \"gnu\", \"musl\", \"msvc\", \"none\", …"),
                field("pointer_width", "int: 16 / 32 / 64"),
            ]),
            "build" => Some(vec![
                field("debug", "bool: not --release"),
                field("release", "bool: --release"),
                field("test", "bool: vex test / vmm test (and the LSP)"),
            ]),
            _ => None,
        };
    }
    let snippet = |label: &str, snip: &str, detail: &str| {
        json!({ "label": label, "kind": 3, "detail": detail, "insertText": snip, "insertTextFormat": 2 })
    };
    Some(vec![
        json!({ "label": "target", "kind": 9, "detail": "target.os / arch / abi / pointer_width" }),
        json!({ "label": "build", "kind": 9, "detail": "build.debug / release / test" }),
        snippet("feature", "feature(\"${1:name}\")", "feature(\"name\") bool"),
        snippet("define", "define(\"${1:NAME}\")", "define(\"NAME\"): bool / string / int"),
        json!({ "label": "true", "kind": 14 }),
        json!({ "label": "false", "kind": 14 }),
    ])
}

/// SignatureHelp for Vex function `func_id`; `is_method` hides the `self` parameter. `active` is the index
/// of the argument the cursor is in (clamped to the last parameter).
fn func_signature(ast: &AstPool, sema: &Sema, func_id: FuncId, is_method: bool, active: usize) -> Value {
    let finfo = sema.func(func_id);
    let skip = usize::from(is_method && !finfo.params.is_empty());
    let param_strs: Vec<String> = finfo.params[skip..]
        .iter()
        .map(|p| format!("{}{} {}", if p.mutable { "mut " } else { "" }, sema.type_name(p.ty), p.name))
        .collect();
    let qualified = match finfo.owner {
        Some(od) => {
            let oname = sema
                .structs
                .get(&od)
                .map(|s| s.name.as_str())
                .or_else(|| sema.enums.get(&od).map(|e| e.name.as_str()))
                .or_else(|| sema.distincts.get(&od).map(|d| d.name.as_str()))
                .unwrap_or("");
            if oname.is_empty() { finfo.name.clone() } else { format!("{oname}.{}", finfo.name) }
        }
        None => finfo.name.clone(),
    };
    let label = format!("{} {qualified}({})", sema.type_name(finfo.ret), param_strs.join(", "));
    let parameters: Vec<Value> = param_strs.iter().map(|s| json!({ "label": s })).collect();
    let mut sig = json!({ "label": label, "parameters": parameters });
    if let Some(d) = func_doc(ast, sema, func_id)
        && !d.is_empty()
    {
        sig["documentation"] = json!({ "kind": "markdown", "value": d });
    }
    json!({
        "signatures": [sig],
        "activeSignature": 0,
        "activeParameter": active.min(param_strs.len().saturating_sub(1)),
    })
}

/// The innermost call whose `(` is still open at `offset`, found by scanning the text backwards:
/// (callee path like `add`, `mod.f`, `v.field.method`, index of the argument the cursor is in).
/// Gives up at a `;` or an unclosed `{`/`[` (the cursor isn't inside a call's argument list).
fn open_call_at(text: &str, offset: usize) -> Option<(String, usize)> {
    let b = text.as_bytes().get(..offset)?;
    let (mut depth, mut commas) = (0usize, 0usize);
    let mut i = b.len();
    let open = loop {
        if i == 0 {
            return None;
        }
        i -= 1;
        match b[i] {
            q @ (b'"' | b'\'') => {
                // Skip back over the literal (same line), honouring backslash escapes.
                loop {
                    if i == 0 || b[i - 1] == b'\n' {
                        break;
                    }
                    i -= 1;
                    if b[i] == q && (i == 0 || b[i - 1] != b'\\') {
                        break;
                    }
                }
            }
            b')' | b']' | b'}' => depth += 1,
            b'(' if depth == 0 => break i,
            b'(' | b'[' | b'{' if depth > 0 => depth -= 1,
            b'[' | b'{' | b';' => return None,
            b',' if depth == 0 => commas += 1,
            _ => {}
        }
    };
    let mut head = text[..open].trim_end();
    // Explicit type arguments: `id<int>(`.
    if head.ends_with('>') {
        let mut d = 0usize;
        let mut cut = None;
        for (j, c) in head.char_indices().rev() {
            match c {
                '>' => d += 1,
                '<' => {
                    d -= 1;
                    if d == 0 {
                        cut = Some(j);
                        break;
                    }
                }
                _ => {}
            }
        }
        head = head[..cut?].trim_end();
    }
    let start = head.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.').len();
    let callee = &head[start..];
    if callee.is_empty() || callee.starts_with('.') || callee.ends_with('.') || callee.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    Some((callee.to_string(), commas))
}

/// Formatted signature of a single C++ function, method, or constructor overload for LSP signatureHelp.
struct CppSig {
    label: String,
    params: Vec<String>,
    variadic: bool,
}

/// Formats a single C++ parameter for LSP completion details and signature help.
fn format_cpp_param(p: &crate::cpp_import::CppParam) -> String {
    let mut s = if p.name.is_empty() {
        p.qual_type.clone()
    } else {
        format!("{} {}", p.qual_type, p.name)
    };
    if p.has_default {
        s.push_str(" = ...");
    }
    s
}

/// Formats a C++ parameter list (including trailing `...` when variadic).
fn format_cpp_params(params: &[crate::cpp_import::CppParam], variadic: bool) -> String {
    let mut parts: Vec<String> = params.iter().map(format_cpp_param).collect();
    if variadic {
        parts.push("...".to_string());
    }
    parts.join(", ")
}

/// Resolved callee target from source text for LSP signatureHelp: Vex function/method, C function, or C++ overload set.
enum CalleeText<'a> {
    /// A Vex function, and whether it is called as a method (hiding `self`).
    Func(FuncId, bool),
    C(&'a crate::c_import::CFunc),
    Cpp(Vec<CppSig>),
}

/// Resolves a callee path from the text (`f`, `mod.f`, `c.puts`, `cpp.ns.fn`, `local.field.method`)
/// using the last analysis: module items, C/C++ namespaces, and methods on a local's (field's) type.
fn resolve_callee_text<'a>(sema: &'a Sema, module_id: Option<ModuleId>, fid: FileId, offset: u32, callee: &str) -> Option<CalleeText<'a>> {
    let segs: Vec<&str> = callee.split('.').collect();
    let items_of = |m: ModuleId| sema.module_items.get(m.idx());
    let (&last, path) = segs.split_last()?;

    // Receiver: the latest local of that name declared before the cursor, then fields.
    if !path.is_empty()
        && let Some(local) = sema.locals.iter().rev().find(|l| l.span.file_id == fid && l.span.start <= offset && l.name == path[0])
    {
        let mut ty = local.ty;
        for field in &path[1..] {
            let sd = struct_of(sema, ty)?;
            ty = sema.structs.get(&sd)?.fields.iter().find(|f| f.name == *field)?.ty;
        }
        match sema.types.get(strip_ptr(sema, ty)) {
            Type::Struct(d) | Type::Enum(d) => {
                let decl = *d;
                let f = sema.methods.get(&(decl, last.to_string())).or_else(|| sema.methods.get(&(sema.origin(decl), last.to_string())))?;
                return Some(CalleeText::Func(*f, true));
            }
            Type::CppRecord { header, record } => {
                let rec = &sema.cpp_headers[*header].records[*record];
                if last == "delete" && rec.has_public_dtor {
                    return Some(CalleeText::Cpp(vec![CppSig {
                        label: "void delete()".to_string(),
                        params: Vec::new(),
                        variadic: false,
                    }]));
                }
                let sigs: Vec<CppSig> = rec
                    .methods
                    .get(last)?
                    .iter()
                    .filter(|m| !m.is_static)
                    .map(|m| {
                        let params: Vec<String> = m.params.iter().map(format_cpp_param).collect();
                        let mut p_str = params.join(", ");
                        if m.variadic {
                            p_str.push_str(if p_str.is_empty() { "..." } else { ", ..." });
                        }
                        let const_kw = if m.is_const { " const" } else { "" };
                        CppSig {
                            label: format!("{} {}({p_str}){const_kw}", m.ret, m.name),
                            params,
                            variadic: m.variadic,
                        }
                    })
                    .collect();
                return (!sigs.is_empty()).then_some(CalleeText::Cpp(sigs));
            }
            _ => return None,
        }
    }

    let module = module_id?;
    if path.is_empty() {
        return match items_of(module)?.get(last)? {
            Item::Func(f) => Some(CalleeText::Func(*f, false)),
            _ => None,
        };
    }
    let mut cur = *items_of(module)?.get(path[0])?;
    for seg in &path[1..] {
        cur = match cur {
            Item::Module(m) => *items_of(m)?.get(*seg)?,
            Item::CppNs { header, ns } => {
                let ns_ref = &sema.cpp_headers[header].namespaces[ns];
                if let Some(&child) = ns_ref.children.get(*seg) {
                    Item::CppNs { header, ns: child }
                } else if let Some(&record) = ns_ref.records.get(*seg) {
                    Item::CppRecord { header, record }
                } else {
                    return None;
                }
            }
            _ => return None,
        };
    }
    match cur {
        Item::Module(m) => match items_of(m)?.get(last)? {
            Item::Func(f) => Some(CalleeText::Func(*f, false)),
            _ => None,
        },
        Item::Struct(d) | Item::Distinct(d) | Item::Enum(d) => sema.assoc_funcs.get(&(d, last.to_string())).map(|&f| CalleeText::Func(f, false)),
        Item::CNs(h) => sema.headers[h].funcs.get(last).map(CalleeText::C),
        Item::CppNs { header, ns } => {
            let funcs = sema.cpp_headers[header].namespaces[ns].funcs.get(last)?;
            let sigs: Vec<CppSig> = funcs
                .iter()
                .map(|f| {
                    let params: Vec<String> = f.params.iter().map(format_cpp_param).collect();
                    let mut p_str = params.join(", ");
                    if f.variadic {
                        p_str.push_str(if p_str.is_empty() { "..." } else { ", ..." });
                    }
                    CppSig {
                        label: format!("{} {}({p_str})", f.ret, f.name),
                        params,
                        variadic: f.variadic,
                    }
                })
                .collect();
            (!sigs.is_empty()).then_some(CalleeText::Cpp(sigs))
        }
        Item::CppRecord { header, record } => {
            let rec = &sema.cpp_headers[header].records[record];
            if last == "new" && !rec.is_abstract && !rec.ctors.is_empty() {
                let sigs: Vec<CppSig> = rec
                    .ctors
                    .iter()
                    .map(|c| {
                        let params: Vec<String> = c.params.iter().map(format_cpp_param).collect();
                        let p_str = params.join(", ");
                        CppSig {
                            label: format!("mut {}* {}.new({p_str})", rec.name, rec.name),
                            params,
                            variadic: false,
                        }
                    })
                    .collect();
                return Some(CalleeText::Cpp(sigs));
            }
            let sigs: Vec<CppSig> = rec
                .methods
                .get(last)?
                .iter()
                .filter(|m| m.is_static)
                .map(|m| {
                    let params: Vec<String> = m.params.iter().map(format_cpp_param).collect();
                    let mut p_str = params.join(", ");
                    if m.variadic {
                        p_str.push_str(if p_str.is_empty() { "..." } else { ", ..." });
                    }
                    CppSig {
                        label: format!("static {} {}({p_str})", m.ret, m.name),
                        params,
                        variadic: m.variadic,
                    }
                })
                .collect();
            (!sigs.is_empty()).then_some(CalleeText::Cpp(sigs))
        }
        _ => None,
    }
}

/// Strips one pointer level.
fn strip_ptr(sema: &Sema, ty: TypeId) -> TypeId {
    match sema.types.get(ty) {
        Type::Ptr { pointee, .. } => *pointee,
        _ => ty,
    }
}

/// Struct declaration behind a (pointer to a) struct type.
fn struct_of(sema: &Sema, ty: TypeId) -> Option<DeclId> {
    match sema.types.get(strip_ptr(sema, ty)) {
        Type::Struct(d) => Some(*d),
        _ => None,
    }
}

fn find_dot_receiver(
    ast: &AstPool,
    index: &SpanIndex,
    fid: FileId,
    offset: u32,
    sf: &SourceFile,
) -> Option<ExprId> {
    for probe in [offset, offset.saturating_sub(1)] {
        let stack = index.query_stack(fid, probe);
        for node in stack {
            if let NodeRef::Expr(e) = node
                && let ExprKind::Field { base, name } = &ast.expr(e).kind
                && offset >= ast.expr(*base).span.end
                && offset <= name.span.end.max(ast.expr(e).span.end)
            {
                return Some(*base);
            }
        }
    }

    // Fallback: look backwards in source text for a trailing `.` and query the expression right before it
    let prefix = sf.text.get(..offset as usize).unwrap_or("");
    let trimmed = prefix.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
    if let Some(before_dot) = trimmed.strip_suffix('.') {
        let recv_end = before_dot.trim_end().len() as u32;
        if recv_end > 0 {
            let stack = index.query_stack(fid, recv_end.saturating_sub(1));
            for node in stack {
                if let NodeRef::Expr(e) = node {
                    if let ExprKind::Field { base, name } = &ast.expr(e).kind
                        && name.name.is_empty()
                    {
                        return Some(*base);
                    }
                    return Some(e);
                }
            }
        }
    }
    None
}

/// Extracts all identifier segments from a chained field-access expression like `cpp.ns.Class`.
fn expr_ident_chain(ast: &AstPool, mut e: ExprId) -> Option<Vec<&str>> {
    let mut segs = Vec::new();
    loop {
        match &ast.expr(e).kind {
            ExprKind::Ident(name) => {
                segs.push(name.as_str());
                segs.reverse();
                return Some(segs);
            }
            ExprKind::Field { base, name } => {
                if name.name.is_empty() {
                    return None;
                }
                segs.push(name.name.as_str());
                e = *base;
            }
            _ => return None,
        }
    }
}

fn complete_dot(
    ast: &AstPool,
    sema: &Sema,
    current_module: Option<ModuleId>,
    base_expr: ExprId,
) -> Vec<Value> {
    // 1. Check if `base_expr` is an imported module, C/C++ namespace/class/enum, Vex enum, or built-in type namespace
    if let Some(segs) = expr_ident_chain(ast, base_expr) {
        let is_local = segs.len() == 1 && matches!(sema.expr_res.get(base_expr.idx()), Some(Res::Local(_)));
        if !is_local
            && let Some(ns_items) = complete_namespace(ast, sema, current_module, &segs)
        {
            return ns_items;
        }
    }

    // 2. Expression receiver dot completion (`expr.`)
    complete_type_members(ast, sema, current_module, sema.ty(base_expr))
}

/// Walks a chain of struct field accesses starting from `ty` (auto-dereferencing pointers).
fn walk_field_chain(
    sema: &Sema,
    current_module: Option<ModuleId>,
    mut ty: TypeId,
    fields: &[&str],
) -> Option<TypeId> {
    for &fname in fields {
        let target = strip_ptr(sema, ty);
        let Type::Struct(sd) = sema.types.get(target) else {
            return None;
        };
        let sinfo = sema.structs.get(sd)?;
        let field = sinfo
            .fields
            .iter()
            .find(|f| f.name == fname && (f.is_pub || Some(sinfo.module) == current_module))?;
        ty = field.ty;
    }
    Some(ty)
}

/// Text-based fallback for dot completion in positions where the receiver is not an `Expr`
/// (e.g. `match` arm patterns like `Option.`, generic type receivers like `Option<T>.`,
/// module-qualified enums like `core.Option.`, or incomplete lines dropped during parse recovery).
fn complete_dot_by_text(
    ast: &AstPool,
    sema: &Sema,
    current_module: Option<ModuleId>,
    fid: FileId,
    offset: u32,
    sf: &SourceFile,
) -> Option<Vec<Value>> {
    let prefix = sf.text.get(..offset as usize)?;
    let trimmed = prefix.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_');
    let before_dot = trimmed.strip_suffix('.')?.trim_end();
    let segments = extract_dotted_receiver_path(before_dot);
    if segments.is_empty() {
        return None;
    }

    // If the first segment matches a local variable before `offset` (e.g. `x.` or `self.stores.`),
    // walk any chained field accesses and complete members of the resulting type.
    if let Some(local) = sema
        .locals
        .iter()
        .rev()
        .find(|l| l.span.file_id == fid && l.span.start <= offset && l.name == segments[0])
        && let Some(ty) = walk_field_chain(sema, current_module, local.ty, &segments[1..])
    {
        let items = complete_type_members(ast, sema, current_module, ty);
        if !items.is_empty() {
            return Some(items);
        }
    }

    if segments[0] == "ctx"
        && !sema.locals.iter().any(|l| l.span.file_id == fid && l.span.start <= offset && l.name == "ctx")
        && let Some(items) = complete_ctx(ast, sema, current_module, &segments[1..])
    {
        return Some(items);
    }

    // Module global variable receiver (e.g. `my_global.field.`).
    if let Some(mid) = current_module
        && let Some(Item::Global(g)) = sema.module_items.get(mid.idx()).and_then(|m| m.get(segments[0]))
        && let Some(ty) = walk_field_chain(sema, current_module, sema.global(*g).ty, &segments[1..])
    {
        let items = complete_type_members(ast, sema, current_module, ty);
        if !items.is_empty() {
            return Some(items);
        }
    }

    complete_namespace(ast, sema, current_module, &segments)
}

/// Completion after `ctx.` (visible context fields + module qualifiers), `ctx.mod.` (that module's fields),
/// and `ctx.field.` / `ctx.mod.field.` (the field type's members). `rest` is the path after `ctx`.
/// Mirrors `Binder::ctx_access`: `None` when a module item is named `ctx` or the path is not a context access.
fn complete_ctx(ast: &AstPool, sema: &Sema, current_module: Option<ModuleId>, rest: &[&str]) -> Option<Vec<Value>> {
    let module_items = current_module.and_then(|m| sema.module_items.get(m.idx()));
    if module_items.is_some_and(|items| items.contains_key("ctx")) {
        return None;
    }
    let visible = |f: &CtxFieldInfo| f.is_pub || f.module.is_none() || f.module == current_module;
    // A `ctx.<name>` qualifier: an imported module or the current module's last path segment.
    let ctx_module = |name: &str| -> Option<ModuleId> {
        if let Some(&Item::Module(m)) = module_items.and_then(|items| items.get(name)) {
            return Some(m);
        }
        let cur = current_module?;
        ast.module(cur).path.last().is_some_and(|i| i.name == name).then_some(cur)
    };
    let field_item = |f: &CtxFieldInfo| {
        let doc = f.decl.and_then(|(d, i)| match &ast.decls.get(d.idx())?.kind {
            DeclKind::Context { fields, .. } => fields.get(i)?.doc.as_deref(),
            _ => None,
        });
        let detail = match f.module {
            Some(m) => format!("{} (ctx.{}.{})", sema.type_name(f.ty), ast.module(m).path.last().map_or("", |i| i.name.as_str()), f.name),
            None => format!("{} (built-in)", sema.type_name(f.ty)),
        };
        with_doc(json!({ "label": f.name, "kind": 5, "detail": detail }), doc)
    };

    match rest {
        [] => {
            let mut items = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for f in sema.ctx_fields.iter().filter(|f| visible(f)) {
                if seen.insert(f.name.as_str()) {
                    items.push(field_item(f));
                }
            }
            // Module qualifiers (needed for ambiguous names): imported modules and the current one.
            let mut quals: Vec<(String, ModuleId)> = module_items
                .into_iter()
                .flat_map(|items| items.iter())
                .filter_map(|(name, it)| if let Item::Module(m) = it { Some((name.clone(), *m)) } else { None })
                .collect();
            if let Some(cur) = current_module
                && let Some(seg) = ast.module(cur).path.last()
            {
                quals.push((seg.name.clone(), cur));
            }
            quals.sort();
            let mut seen_mods = std::collections::HashSet::new();
            for (name, m) in quals {
                let has_fields = sema.ctx_fields.iter().any(|f| f.module == Some(m) && visible(f));
                if has_fields && !seen.contains(name.as_str()) && seen_mods.insert(m) {
                    items.push(json!({ "label": name, "kind": 9, "detail": format!("context fields of `{}`", ast.module(m).dotted()) }));
                }
            }
            Some(items)
        }
        [name] => {
            if let Some(f) = sema.ctx_fields.iter().find(|f| f.name == *name && visible(f)) {
                return Some(complete_type_members(ast, sema, current_module, f.ty));
            }
            let m = ctx_module(name)?;
            Some(sema.ctx_fields.iter().filter(|f| f.module == Some(m) && visible(f)).map(field_item).collect())
        }
        [first, tail @ ..] => {
            if let Some(f) = sema.ctx_fields.iter().find(|f| f.name == *first && visible(f))
                && let Some(ty) = walk_field_chain(sema, current_module, f.ty, tail)
            {
                return Some(complete_type_members(ast, sema, current_module, ty));
            }
            let m = ctx_module(first)?;
            let (&name, subfields) = tail.split_first()?;
            let f = sema.ctx_fields.iter().find(|f| f.module == Some(m) && f.name == name && visible(f))?;
            let ty = walk_field_chain(sema, current_module, f.ty, subfields)?;
            Some(complete_type_members(ast, sema, current_module, ty))
        }
    }
}

/// Completes field names inside `StructName { ... }` when `offset` is in a field-name position
/// (before `:`), both when the literal parsed into the AST and when it is still incomplete
/// (no `:` or `}` yet). Returns `None` in field-value positions (after `:`) so scope completion runs.
fn complete_struct_lit(
    ast: &AstPool,
    sema: &Sema,
    index: &SpanIndex,
    module_id: Option<ModuleId>,
    fid: FileId,
    offset: u32,
    sf: &SourceFile,
) -> Option<Vec<Value>> {
    let open_brace = find_open_struct_brace(&sf.text, offset as usize)?;
    let inside = sf.text.get(open_brace + 1..offset as usize)?;
    if !struct_lit_tail_is_field_name(inside) {
        return None;
    }

    enum StructTarget {
        Vex(DeclId),
        Cpp(usize, usize),
    }

    let mut target = None;
    for node in index.query_stack(fid, offset) {
        if let NodeRef::Expr(e) = node
            && let ExprKind::StructLit { .. } = &ast.expr(e).kind
            && ast.expr(e).span.start <= open_brace as u32
            && ast.expr(e).span.end >= open_brace as u32
        {
            target = match sema.types.get(sema.ty(e)) {
                Type::Struct(sd) => Some(StructTarget::Vex(*sd)),
                Type::CppRecord { header, record } => Some(StructTarget::Cpp(*header, *record)),
                _ => None,
            };
            if target.is_some() {
                break;
            }
        }
    }

    if target.is_none() {
        let before = sf.text.get(..open_brace)?.trim_end();
        let (path_start, segments) = extract_struct_lit_type_path(before);
        if segments.is_empty() {
            return None;
        }
        let lead = before[..path_start].trim_end();
        let prev_word = &lead[lead.trim_end_matches(is_ident_char).len()..];
        if matches!(prev_word, "struct" | "enum" | "interface" | "attribute" | "distinct") {
            return None;
        }
        let mid = module_id?;
        let mut cur = *sema.module_items.get(mid.idx())?.get(segments[0])?;
        for &seg in &segments[1..] {
            cur = match cur {
                Item::Module(m) => *sema.module_items.get(m.idx())?.get(seg)?,
                Item::CppNs { header, ns } => {
                    let ns_ref = &sema.cpp_headers[header].namespaces[ns];
                    if let Some(&child) = ns_ref.children.get(seg) {
                        Item::CppNs { header, ns: child }
                    } else if let Some(&record) = ns_ref.records.get(seg) {
                        Item::CppRecord { header, record }
                    } else {
                        return None;
                    }
                }
                _ => return None,
            };
        }
        target = match cur {
            Item::Struct(sd) => Some(StructTarget::Vex(sd)),
            Item::CppRecord { header, record } => Some(StructTarget::Cpp(header, record)),
            _ => None,
        };
    }

    let target = target?;
    let used = collect_struct_lit_used_fields(&sf.text[open_brace + 1..]);
    let mut items = Vec::new();
    match target {
        StructTarget::Vex(sd) => {
            if let Some(sinfo) = sema.structs.get(&sd) {
                for f in &sinfo.fields {
                    if (f.is_pub || Some(sinfo.module) == module_id) && !used.contains(f.name.as_str()) {
                        items.push(with_doc(
                            json!({
                                "label": f.name,
                                "kind": 5, // Field
                                "detail": sema.type_name(f.ty),
                                "insertText": format!("{}: ", f.name),
                            }),
                            field_doc(ast, sd, &f.name),
                        ));
                    }
                }
            }
        }
        StructTarget::Cpp(header, record) => {
            let rec = &sema.cpp_headers[header].records[record];
            if rec.is_pod {
                for (fname, fty) in &rec.fields {
                    if !used.contains(fname.as_str()) {
                        items.push(json!({
                            "label": fname,
                            "kind": 5, // Field
                            "detail": fty,
                            "insertText": format!("{fname}: "),
                        }));
                    }
                }
            }
        }
    }
    (!items.is_empty()).then_some(items)
}

/// Byte index of the innermost unclosed `{` before `offset`, ignoring strings and `//` comments.
/// Returns `None` if an unclosed `(`, `[`, or a depth-0 `;` appears before `{`.
fn find_open_struct_brace(text: &str, offset: usize) -> Option<usize> {
    let prefix = text.get(..offset)?;
    let mut depth = 0usize;
    let mut line_end = prefix.len();
    loop {
        let line_start = prefix[..line_end].rfind('\n').map_or(0, |i| i + 1);
        let line = &prefix[line_start..line_end];
        let code_end = line_code_len(line);
        let b = line.as_bytes();
        let mut i = code_end;
        while i > 0 {
            i -= 1;
            match b[i] {
                q @ (b'"' | b'\'') => {
                    while i > 0 {
                        i -= 1;
                        if b[i] == q && (i == 0 || b[i - 1] != b'\\') {
                            break;
                        }
                    }
                }
                b')' | b']' | b'}' => depth += 1,
                b'{' if depth == 0 => return Some(line_start + i),
                b'(' | b'[' | b';' if depth == 0 => return None,
                b'(' | b'[' | b'{' => depth -= 1,
                _ => {}
            }
        }
        if line_start == 0 {
            return None;
        }
        line_end = line_start - 1;
    }
}

/// Length of `line` before any `//` comment outside string/char literals.
fn line_code_len(line: &str) -> usize {
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            q @ (b'"' | b'\'') => {
                i += 1;
                while i < b.len() {
                    if b[i] == b'\\' {
                        i += 2;
                    } else if b[i] == q {
                        i += 1;
                        break;
                    } else {
                        i += 1;
                    }
                }
            }
            b'/' if i + 1 < b.len() && b[i + 1] == b'/' => return i,
            _ => i += 1,
        }
    }
    b.len()
}

/// Advances `i` past whitespace and `//` / `/* ... */` comments in `b`.
fn skip_ws_and_comments(b: &[u8], mut i: usize) -> usize {
    while i < b.len() {
        if b[i].is_ascii_whitespace() {
            i += 1;
        } else if i + 1 < b.len() && b[i] == b'/' && b[i + 1] == b'/' {
            i += 2;
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if i + 1 < b.len() && b[i] == b'/' && b[i + 1] == b'*' {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(b.len());
        } else {
            break;
        }
    }
    i
}

/// True if the text between `{` and the cursor ends in a struct-literal field-name position
/// (empty or a single identifier prefix after `{` or a depth-0 `,`, with no `:`).
fn struct_lit_tail_is_field_name(inside: &str) -> bool {
    let b = inside.as_bytes();
    let mut i = 0;
    let mut depth = 0usize;
    let mut seg_start = 0usize;
    while i < b.len() {
        let next = skip_ws_and_comments(b, i);
        if next != i {
            i = next;
            continue;
        }
        match b[i] {
            q @ (b'"' | b'\'') => {
                i += 1;
                while i < b.len() {
                    if b[i] == b'\\' {
                        i += 2;
                    } else if b[i] == q {
                        i += 1;
                        break;
                    } else {
                        i += 1;
                    }
                }
            }
            b'(' | b'[' | b'{' => {
                depth += 1;
                i += 1;
            }
            b')' | b']' | b'}' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b',' if depth == 0 => {
                i += 1;
                seg_start = i;
            }
            _ => i += 1,
        }
    }
    if depth != 0 {
        return false;
    }
    let tail = &b[seg_start..];
    let mut j = skip_ws_and_comments(tail, 0);
    if j == tail.len() {
        return true;
    }
    if !(tail[j].is_ascii_alphabetic() || tail[j] == b'_') {
        return false;
    }
    while j < tail.len() && (tail[j].is_ascii_alphanumeric() || tail[j] == b'_') {
        j += 1;
    }
    skip_ws_and_comments(tail, j) == tail.len()
}

/// Collects field names already assigned (`name: ...`) at depth 0 inside a struct literal body
/// starting right after `{`.
fn collect_struct_lit_used_fields(after_brace: &str) -> std::collections::HashSet<&str> {
    let mut used = std::collections::HashSet::new();
    let b = after_brace.as_bytes();
    let mut i = 0;
    let mut depth = 0usize;
    let mut at_seg_start = true;
    while i < b.len() {
        i = skip_ws_and_comments(b, i);
        if i >= b.len() {
            break;
        }
        if depth == 0 && at_seg_start {
            at_seg_start = false;
            if b[i].is_ascii_alphabetic() || b[i] == b'_' {
                let start = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                let end = i;
                let after = skip_ws_and_comments(b, i);
                if after < b.len() && b[after] == b':' {
                    used.insert(&after_brace[start..end]);
                    i = after + 1;
                    continue;
                }
                continue;
            }
        }
        match b[i] {
            q @ (b'"' | b'\'') => {
                i += 1;
                while i < b.len() {
                    if b[i] == b'\\' {
                        i += 2;
                    } else if b[i] == q {
                        i += 1;
                        break;
                    } else {
                        i += 1;
                    }
                }
            }
            b'(' | b'[' | b'{' => {
                depth += 1;
                i += 1;
            }
            b')' | b']' => {
                depth = depth.saturating_sub(1);
                i += 1;
            }
            b'}' => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
                i += 1;
            }
            b';' if depth == 0 => break,
            b',' if depth == 0 => {
                at_seg_start = true;
                i += 1;
            }
            _ => i += 1,
        }
    }
    used
}

/// Like `extract_dotted_receiver_path`, also returning the byte offset in `before` where the path begins.
fn extract_struct_lit_type_path(before: &str) -> (usize, Vec<&str>) {
    let bytes = before.as_bytes();
    let mut end = bytes.len();
    if end > 0 && bytes[end - 1] == b'>' {
        let mut depth = 0usize;
        let mut i = end;
        while i > 0 {
            i -= 1;
            match bytes[i] {
                b'>' => depth += 1,
                b'<' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        end = i;
                        break;
                    }
                }
                _ => {}
            }
        }
        while end > 0 && bytes[end - 1].is_ascii_whitespace() {
            end -= 1;
        }
    }
    let mut segments = Vec::new();
    let mut pos = end;
    loop {
        let ident_end = pos;
        while pos > 0 && (bytes[pos - 1].is_ascii_alphanumeric() || bytes[pos - 1] == b'_') {
            pos -= 1;
        }
        if pos == ident_end {
            break;
        }
        segments.push(&before[pos..ident_end]);
        if pos > 0 && bytes[pos - 1] == b'.' {
            pos -= 1;
        } else {
            break;
        }
    }
    segments.reverse();
    (pos, segments)
}

/// Extracts a trailing dotted identifier path (stripping any balanced `<...>` generic args on the
/// final segment), e.g. `"    Option<T>"` -> `["Option"]`, `"core.Option"` -> `["core", "Option"]`.
fn extract_dotted_receiver_path(before_dot: &str) -> Vec<&str> {
    let bytes = before_dot.as_bytes();
    let mut end = bytes.len();
    // Strip trailing balanced `<...>` generic arguments if present.
    if end > 0 && bytes[end - 1] == b'>' {
        let mut depth = 0usize;
        let mut i = end;
        while i > 0 {
            i -= 1;
            match bytes[i] {
                b'>' => depth += 1,
                b'<' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        end = i;
                        break;
                    }
                }
                _ => {}
            }
        }
        while end > 0 && bytes[end - 1].is_ascii_whitespace() {
            end -= 1;
        }
    }

    let mut segments = Vec::new();
    let mut pos = end;
    loop {
        let ident_end = pos;
        while pos > 0 && (bytes[pos - 1].is_ascii_alphanumeric() || bytes[pos - 1] == b'_') {
            pos -= 1;
        }
        if pos == ident_end {
            break;
        }
        segments.push(&before_dot[pos..ident_end]);
        if pos > 0 && bytes[pos - 1] == b'.' {
            pos -= 1;
        } else {
            break;
        }
    }
    segments.reverse();
    segments
}

fn complete_namespace(
    ast: &AstPool,
    sema: &Sema,
    current_module: Option<ModuleId>,
    segments: &[&str],
) -> Option<Vec<Value>> {
    let mut items = Vec::new();
    if let Some(mid) = current_module
        && let Some(m_items) = sema.module_items.get(mid.idx())
        && let Some(&first) = m_items.get(segments[0])
    {
        let mut resolved = Some((mid, first));
        for &seg in &segments[1..] {
            let Some((_, cur)) = resolved else { break };
            resolved = match cur {
                Item::Module(target_mod) => sema
                    .module_items
                    .get(target_mod.idx())
                    .and_then(|ti| ti.get(seg).copied())
                    .map(|it| (target_mod, it)),
                Item::CppNs { header, ns } => {
                    let ns_ref = &sema.cpp_headers[header].namespaces[ns];
                    if let Some(&child) = ns_ref.children.get(seg) {
                        Some((mid, Item::CppNs { header, ns: child }))
                    } else if let Some(&record) = ns_ref.records.get(seg) {
                        Some((mid, Item::CppRecord { header, record }))
                    } else if let Some(&enum_idx) = ns_ref.enums.get(seg) {
                        Some((mid, Item::CppEnum { header, enum_idx }))
                    } else {
                        None
                    }
                }
                _ => None,
            };
        }

        if let Some((owner_mod, item)) = resolved {
            match item {
                Item::Module(target_mod) => {
                    items.extend(module_pub_items(ast, sema, target_mod));
                    return Some(items);
                }
                Item::CNs(h) => {
                    let header = &sema.headers[h];
                    let mut fn_names: Vec<_> = header.funcs.values().collect();
                    fn_names.sort_by(|a, b| a.name.cmp(&b.name));
                    for cf in fn_names {
                        items.push(json!({
                            "label": cf.name,
                            "kind": 3, // Function
                            "detail": format!("{} ({})", cf.ret, cf.params.join(", ")),
                        }));
                    }
                    let mut rec_names: Vec<_> = header.records.keys().collect();
                    rec_names.sort();
                    for r in rec_names {
                        if !r.contains(' ') {
                            items.push(json!({
                                "label": r,
                                "kind": 22, // Struct
                                "detail": format!("C struct {r}"),
                            }));
                        }
                    }
                    let mut val_names: Vec<_> = header.values.iter().collect();
                    val_names.sort_by_key(|(k, _)| *k);
                    for (v, ty) in val_names {
                        items.push(json!({
                            "label": v,
                            "kind": 21, // Constant
                            "detail": ty,
                        }));
                    }
                    return Some(items);
                }
                Item::CppNs { header, ns } => {
                    let h = &sema.cpp_headers[header];
                    let ns_ref = &h.namespaces[ns];
                    let mut seen = std::collections::HashSet::new();

                    let mut children: Vec<_> = ns_ref.children.iter().collect();
                    children.sort_by_key(|(k, _)| *k);
                    for (name, &child_idx) in children {
                        if seen.insert(name.as_str()) {
                            items.push(json!({
                                "label": name,
                                "kind": 9, // Module
                                "detail": format!("namespace {}", h.namespaces[child_idx].qualified),
                            }));
                        }
                    }

                    let mut funcs: Vec<_> = ns_ref.funcs.iter().collect();
                    funcs.sort_by_key(|(k, _)| *k);
                    for (name, overloads) in funcs {
                        let Some(first) = overloads.first() else { continue };
                        if seen.insert(name.as_str()) {
                            let mut detail = format!("{} ({})", first.ret, format_cpp_params(&first.params, first.variadic));
                            let doc = if overloads.len() > 1 {
                                detail.push_str(&format!(" (+{} overloads)", overloads.len() - 1));
                                let lines: Vec<String> = overloads
                                    .iter()
                                    .map(|f| format!("{} {}({})", f.ret, f.name, format_cpp_params(&f.params, f.variadic)))
                                    .collect();
                                Some(format!("```cpp\n{}\n```", lines.join("\n")))
                            } else {
                                None
                            };
                            items.push(with_doc(
                                json!({
                                    "label": name,
                                    "kind": 3, // Function
                                    "detail": detail,
                                }),
                                doc.as_deref(),
                            ));
                        }
                    }

                    let mut recs: Vec<_> = ns_ref.records.iter().collect();
                    recs.sort_by_key(|(k, _)| *k);
                    for (name, &rec_idx) in recs {
                        if seen.insert(name.as_str()) {
                            let rec = &h.records[rec_idx];
                            items.push(json!({
                                "label": name,
                                "kind": 22, // Struct
                                "detail": format!("C++ {} {}", if rec.is_pod { "struct" } else { "class" }, rec.qualified_name),
                            }));
                        }
                    }

                    let mut enums: Vec<_> = ns_ref.enums.iter().collect();
                    enums.sort_by_key(|(k, _)| *k);
                    for (name, &enum_idx) in enums {
                        if seen.insert(name.as_str()) {
                            items.push(json!({
                                "label": name,
                                "kind": 13, // Enum
                                "detail": format!("C++ enum {}", h.enums[enum_idx].qualified_name),
                            }));
                        }
                    }

                    let mut enum_consts: Vec<_> = ns_ref.enum_consts.iter().collect();
                    enum_consts.sort_by_key(|(k, _)| *k);
                    for (name, &(ei, _)) in enum_consts {
                        if seen.insert(name.as_str()) {
                            items.push(json!({
                                "label": name,
                                "kind": 20, // EnumMember
                                "detail": h.enums[ei].qualified_name.clone(),
                            }));
                        }
                    }

                    let mut vars: Vec<_> = ns_ref.vars.iter().collect();
                    vars.sort_by_key(|(k, _)| *k);
                    for (name, var) in vars {
                        if seen.insert(name.as_str()) {
                            items.push(json!({
                                "label": name,
                                "kind": 21, // Constant
                                "detail": var.qual_type,
                            }));
                        }
                    }

                    let prefix = if ns_ref.qualified.is_empty() {
                        String::new()
                    } else {
                        format!("{}::", ns_ref.qualified)
                    };
                    let mut typedefs: Vec<(&str, &str)> = h
                        .typedefs
                        .iter()
                        .filter_map(|(k, v)| {
                            let local = if prefix.is_empty() {
                                (!k.contains("::")).then_some(k.as_str())
                            } else {
                                k.strip_prefix(&prefix).filter(|rest| !rest.contains("::"))
                            }?;
                            Some((local, v.as_str()))
                        })
                        .collect();
                    typedefs.sort_by_key(|(k, _)| *k);
                    for (name, target) in typedefs {
                        if seen.insert(name) {
                            items.push(json!({
                                "label": name,
                                "kind": 22, // Struct / Type alias
                                "detail": format!("typedef {target}"),
                            }));
                        }
                    }
                    return Some(items);
                }
                Item::CppRecord { header, record } => {
                    let rec = &sema.cpp_headers[header].records[record];
                    if !rec.is_abstract && !rec.ctors.is_empty() {
                        let first = &rec.ctors[0];
                        let mut detail = format!("({}) -> mut {}*", format_cpp_params(&first.params, false), rec.name);
                        let doc = if rec.ctors.len() > 1 {
                            detail.push_str(&format!(" (+{} overloads)", rec.ctors.len() - 1));
                            let lines: Vec<String> = rec
                                .ctors
                                .iter()
                                .map(|c| format!("{}.new({}) -> mut {}*", rec.name, format_cpp_params(&c.params, false), rec.name))
                                .collect();
                            Some(format!("```vex\n{}\n```", lines.join("\n")))
                        } else {
                            None
                        };
                        items.push(with_doc(
                            json!({
                                "label": "new",
                                "kind": 4, // Constructor
                                "detail": detail,
                            }),
                            doc.as_deref(),
                        ));
                    }
                    let mut statics: Vec<_> = rec
                        .methods
                        .iter()
                        .filter_map(|(name, ms)| {
                            let sms: Vec<_> = ms.iter().filter(|m| m.is_static).collect();
                            (!sms.is_empty()).then_some((name, sms))
                        })
                        .collect();
                    statics.sort_by_key(|(k, _)| *k);
                    for (name, sms) in statics {
                        let first = sms[0];
                        let mut detail = format!("static {} ({})", first.ret, format_cpp_params(&first.params, first.variadic));
                        let doc = if sms.len() > 1 {
                            detail.push_str(&format!(" (+{} overloads)", sms.len() - 1));
                            let lines: Vec<String> = sms
                                .iter()
                                .map(|m| format!("static {} {}({})", m.ret, m.name, format_cpp_params(&m.params, m.variadic)))
                                .collect();
                            Some(format!("```cpp\n{}\n```", lines.join("\n")))
                        } else {
                            None
                        };
                        items.push(with_doc(
                            json!({
                                "label": name,
                                "kind": 2, // Method
                                "detail": detail,
                            }),
                            doc.as_deref(),
                        ));
                    }
                    return Some(items);
                }
                Item::CppEnum { header, enum_idx } => {
                    let en = &sema.cpp_headers[header].enums[enum_idx];
                    for c in &en.constants {
                        items.push(json!({
                            "label": c,
                            "kind": 20, // EnumMember
                            "detail": format!("{}::{c}", en.qualified_name),
                        }));
                    }
                    return Some(items);
                }
                Item::Struct(d) | Item::Distinct(d) => {
                    items.extend(assoc_func_items(ast, sema, current_module, d));
                    if !items.is_empty() {
                        return Some(items);
                    }
                }
                Item::Enum(d) => {
                    if let Some(einfo) = sema.enums.get(&d)
                        && (einfo.is_pub || Some(owner_mod) == current_module)
                    {
                        for (vi, v) in einfo.variants.iter().enumerate() {
                            let detail = if v.fields.is_empty() {
                                format!("{}.{}", einfo.name, v.name)
                            } else {
                                let fs: Vec<String> = v
                                    .fields
                                    .iter()
                                    .map(|f| format!("{} {}", sema.type_name(f.ty), f.name))
                                    .collect();
                                format!("{}.{} {{ {} }}", einfo.name, v.name, fs.join(", "))
                            };
                            items.push(with_doc(
                                json!({
                                    "label": v.name,
                                    "kind": 20, // EnumMember
                                    "detail": detail,
                                }),
                                variant_doc(ast, d, vi),
                            ));
                        }
                        items.extend(assoc_func_items(ast, sema, current_module, d));
                        return Some(items);
                    }
                }
                _ => {}
            }
        }
    }

    if segments.len() == 1 {
        match segments[0] {
            "Arena" => {
                items.push(json!({
                    "label": "create",
                    "kind": 3,
                    "detail": "Arena.create(usize cap) -> Arena",
                }));
                return Some(items);
            }
            "string" => {
                items.push(json!({
                    "label": "format",
                    "kind": 3,
                    "detail": "string.format(mut Arena* a, string fmt, ...) -> string",
                }));
                return Some(items);
            }
            _ => {}
        }
    }
    let _ = ast;
    None
}

/// Associated functions (`Type.fn(...)`) visible on `owner_decl`, sorted by name.
fn assoc_func_items(ast: &AstPool, sema: &Sema, current_module: Option<ModuleId>, owner_decl: DeclId) -> Vec<Value> {
    let origin = sema.origin(owner_decl);
    let mut fns: std::collections::BTreeMap<&str, FuncId> = std::collections::BTreeMap::new();
    for ((d, fname), &fid) in &sema.assoc_funcs {
        if *d == origin {
            fns.entry(fname.as_str()).or_insert(fid);
        } else if *d == owner_decl {
            fns.insert(fname.as_str(), fid);
        }
    }
    let mut items = Vec::new();
    for (fname, fid) in fns {
        let finfo = sema.func(fid);
        if finfo.is_pub || finfo.module == current_module {
            items.push(with_doc(
                json!({
                    "label": fname,
                    "kind": 3, // Function
                    "detail": format_func_sig(sema, fid),
                }),
                func_doc(ast, sema, fid),
            ));
        }
    }
    items
}

/// Public items a module declares itself (not its re-imports), sorted by name: what `mod.` and
/// `import mod.` complete to.
fn module_pub_items(ast: &AstPool, sema: &Sema, target_mod: ModuleId) -> Vec<Value> {
    let mut items = Vec::new();
    if let Some(target_items) = sema.module_items.get(target_mod.idx()) {
        let mut names: Vec<_> = target_items.iter().collect();
        names.sort_by_key(|(k, _)| *k);
        for (name, &it) in names {
            match it {
                Item::Func(f) if sema.func(f).is_pub && sema.func(f).module == Some(target_mod) => {
                    items.push(with_doc(
                        json!({
                            "label": name,
                            "kind": 3, // Function
                            "detail": format_func_sig(sema, f),
                        }),
                        func_doc(ast, sema, f),
                    ));
                }
                Item::Struct(d) if sema.structs[&d].is_pub && sema.structs[&d].module == target_mod => {
                    items.push(with_doc(
                        json!({
                            "label": name,
                            "kind": 22, // Struct
                            "detail": format!("pub struct {name}"),
                        }),
                        decl_doc(ast, d),
                    ));
                }
                Item::Enum(d) if sema.enums[&d].is_pub && sema.enums[&d].module == target_mod => {
                    items.push(with_doc(
                        json!({
                            "label": name,
                            "kind": 13, // Enum
                            "detail": format!("pub enum {name}"),
                        }),
                        decl_doc(ast, d),
                    ));
                }
                Item::Global(g) if sema.global(g).is_pub && sema.global(g).module == target_mod => {
                    items.push(with_doc(
                        json!({
                            "label": name,
                            "kind": 6, // Variable
                            "detail": sema.type_name(sema.global(g).ty),
                        }),
                        decl_doc(ast, sema.global(g).decl),
                    ));
                }
                Item::Iface(d) if sema.ifaces[&d].is_pub && sema.ifaces[&d].module == target_mod => {
                    items.push(with_doc(
                        json!({
                            "label": name,
                            "kind": 8, // Interface
                            "detail": format!("pub interface {name}"),
                        }),
                        decl_doc(ast, d),
                    ));
                }
                Item::Attr(d) if sema.attributes[&d].is_pub && sema.attributes[&d].module == target_mod => {
                    items.push(with_doc(
                        json!({
                            "label": name,
                            "kind": 22,
                            "detail": format!("pub attribute {name}"),
                        }),
                        decl_doc(ast, d),
                    ));
                }
                _ => {}
            }
        }
    }
    items
}

/// Methods visible on `decl` (including generic methods registered on `sema.origin(decl)`), sorted by name.
fn collect_type_methods(
    ast: &AstPool,
    sema: &Sema,
    current_module: Option<ModuleId>,
    decl: DeclId,
) -> Vec<Value> {
    let origin = sema.origin(decl);
    let mut methods: std::collections::BTreeMap<&str, FuncId> = std::collections::BTreeMap::new();
    for ((d, mname), &fid) in &sema.methods {
        if *d == origin {
            methods.entry(mname.as_str()).or_insert(fid);
        } else if *d == decl {
            methods.insert(mname.as_str(), fid);
        }
    }
    let mut items = Vec::new();
    for (mname, fid) in methods {
        let finfo = sema.func(fid);
        if finfo.is_pub || finfo.module == current_module {
            items.push(with_doc(
                json!({
                    "label": mname,
                    "kind": 2, // Method
                    "detail": format_func_sig(sema, fid),
                }),
                func_doc(ast, sema, fid),
            ));
        }
    }
    items
}

/// Members of a type for dot completion (shared by `complete_dot` and the text fallbacks).
fn complete_type_members(
    ast: &AstPool,
    sema: &Sema,
    current_module: Option<ModuleId>,
    bt: crate::types::TypeId,
) -> Vec<Value> {
    let mut items = Vec::new();
    let (target, ptr_mut) = match sema.types.get(bt) {
        Type::Ptr { pointee, mutable, .. } => (*pointee, Some(*mutable)),
        _ => (bt, None),
    };
    match sema.types.get(target).clone() {
        Type::Struct(sd) => {
            if let Some(sinfo) = sema.structs.get(&sd) {
                let origin = sema.origin(sd);
                for f in &sinfo.fields {
                    if f.is_pub || Some(sinfo.module) == current_module {
                        items.push(with_doc(
                            json!({
                                "label": f.name,
                                "kind": 5, // Field
                                "detail": sema.type_name(f.ty),
                            }),
                            field_doc(ast, sd, &f.name).or_else(|| field_doc(ast, origin, &f.name)),
                        ));
                    }
                }
            }
            items.extend(collect_type_methods(ast, sema, current_module, sd));
        }
        Type::Enum(ed) | Type::Distinct(ed) => {
            items.extend(collect_type_methods(ast, sema, current_module, ed));
        }
        Type::String => {
            items.push(json!({ "label": "len", "kind": 5, "detail": "usize" }));
            items.push(json!({ "label": "ptr", "kind": 5, "detail": "u8*" }));
        }
        Type::Slice { elem, mutable } => {
            let ptr_ty = sema.types.display(elem, &|_| "T".into(), &|_| "T".into());
            items.push(json!({ "label": "len", "kind": 5, "detail": "usize" }));
            items.push(json!({
                "label": "ptr",
                "kind": 5,
                "detail": if mutable { format!("mut {ptr_ty}*") } else { format!("{ptr_ty}*") },
            }));
        }
        Type::Array { .. } => {
            items.push(json!({ "label": "len", "kind": 5, "detail": "usize" }));
            items.push(json!({ "label": "ptr", "kind": 5, "detail": "T*" }));
        }
        Type::Arena => {
            items.push(json!({ "label": "len", "kind": 5, "detail": "usize" }));
            items.push(json!({ "label": "cap", "kind": 5, "detail": "usize" }));
            items.push(json!({ "label": "alloc", "kind": 2, "detail": "arena.alloc<T>() -> mut T*" }));
            items.push(json!({ "label": "alloc_slice", "kind": 2, "detail": "arena.alloc_slice<T>(usize n) -> mut T[]" }));
            items.push(json!({ "label": "reset", "kind": 2, "detail": "arena.reset() -> void" }));
            items.push(json!({ "label": "destroy", "kind": 2, "detail": "arena.destroy() -> void" }));
        }
        Type::CNamed(cname) => {
            for h in &sema.headers {
                if let Some(fields) = h.records.get(&cname) {
                    for (fname, fty) in fields {
                        items.push(json!({
                            "label": fname,
                            "kind": 5,
                            "detail": fty,
                        }));
                    }
                    break;
                }
            }
        }
        Type::CppRecord { header, record } => {
            let rec = &sema.cpp_headers[header].records[record];
            if rec.is_pod {
                for (fname, fty) in &rec.fields {
                    items.push(json!({
                        "label": fname,
                        "kind": 5, // Field
                        "detail": fty,
                    }));
                }
            }
            let const_only = ptr_mut == Some(false);
            let mut methods: Vec<_> = rec
                .methods
                .iter()
                .filter_map(|(name, ms)| {
                    let ims: Vec<_> = ms.iter().filter(|m| !m.is_static && (!const_only || m.is_const)).collect();
                    (!ims.is_empty()).then_some((name, ims))
                })
                .collect();
            methods.sort_by_key(|(k, _)| *k);
            for (name, ims) in methods {
                let first = ims[0];
                let const_kw = if first.is_const { " const" } else { "" };
                let mut detail = format!("{} ({}){const_kw}", first.ret, format_cpp_params(&first.params, first.variadic));
                let doc = if ims.len() > 1 {
                    detail.push_str(&format!(" (+{} overloads)", ims.len() - 1));
                    let lines: Vec<String> = ims
                        .iter()
                        .map(|m| {
                            let ck = if m.is_const { " const" } else { "" };
                            format!("{} {}({}){ck}", m.ret, m.name, format_cpp_params(&m.params, m.variadic))
                        })
                        .collect();
                    Some(format!("```cpp\n{}\n```", lines.join("\n")))
                } else {
                    None
                };
                items.push(with_doc(
                    json!({
                        "label": name,
                        "kind": 2, // Method
                        "detail": detail,
                    }),
                    doc.as_deref(),
                ));
            }
            if rec.has_public_dtor && ptr_mut == Some(true) {
                items.push(with_doc(
                    json!({
                        "label": "delete",
                        "kind": 2, // Method
                        "detail": "void delete()",
                    }),
                    Some("Destroy this C++ object (`delete ptr`)."),
                ));
            }
        }
        _ => {}
    }
    items
}

fn decl_doc(ast: &AstPool, d: DeclId) -> Option<&str> {
    ast.decls.get(d.idx())?.doc.as_deref()
}

fn func_doc<'a>(ast: &'a AstPool, sema: &Sema, f: FuncId) -> Option<&'a str> {
    let info = sema.func(f);
    if let Some(d) = info.decl
        && let Some(doc) = decl_doc(ast, d)
    {
        return Some(doc);
    }
    if let Some((orig, _)) = &info.inst
        && let Some(d) = sema.func(*orig).decl
    {
        return decl_doc(ast, d);
    }
    None
}

fn field_doc<'a>(ast: &'a AstPool, struct_decl: DeclId, field_name: &str) -> Option<&'a str> {
    let fields = match &ast.decls.get(struct_decl.idx())?.kind {
        DeclKind::Struct { fields, .. } | DeclKind::Attribute { fields, .. } => fields,
        _ => return None,
    };
    fields.iter().find(|f| f.name.name == field_name)?.doc.as_deref()
}

fn variant_doc(ast: &AstPool, enum_decl: DeclId, variant_idx: usize) -> Option<&str> {
    let DeclKind::Enum { variants, .. } = &ast.decls.get(enum_decl.idx())?.kind else {
        return None;
    };
    variants.get(variant_idx)?.doc.as_deref()
}

fn item_doc<'a>(ast: &'a AstPool, sema: &Sema, it: Item) -> Option<&'a str> {
    match it {
        Item::Func(f) => func_doc(ast, sema, f),
        Item::Struct(d) | Item::Enum(d) | Item::Distinct(d) | Item::Iface(d) | Item::Attr(d) => decl_doc(ast, d),
        Item::Global(g) => decl_doc(ast, sema.global(g).decl),
        Item::Module(m) => ast.modules.get(m.idx())?.doc.as_deref(),
        Item::CNs(_) | Item::CppNs { .. } | Item::CppRecord { .. } | Item::CppEnum { .. } => None,
    }
}

fn with_doc(mut item: Value, doc: Option<&str>) -> Value {
    if let Some(d) = doc
        && !d.is_empty()
    {
        item["documentation"] = json!({ "kind": "markdown", "value": d });
    }
    item
}

fn append_doc(mut md: String, doc: Option<&str>) -> String {
    if let Some(d) = doc
        && !d.is_empty()
    {
        if !md.is_empty() {
            md.push_str("\n\n---\n\n");
        }
        md.push_str(d);
    }
    md
}

fn format_func_sig(sema: &Sema, f: FuncId) -> String {
    let info = sema.func(f);
    let params: Vec<String> = info
        .params
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if i == 0
                && let Some(sk) = info.self_kind
            {
                match sk {
                    SelfKind::Value | SelfKind::Ptr | SelfKind::MutPtr => format!("{} self", sema.type_name(p.ty)),
                }
            } else {
                let ty = sema.type_name(p.ty);
                // `mut T*` / `mut Iface` already carry `mut` in the type name.
                let m = if p.mutable && !ty.starts_with("mut ") { "mut " } else { "" };
                format!("{m}{ty} {}", p.name)
            }
        })
        .collect();
    let pub_kw = if info.is_pub { "pub " } else { "" };
    let qualified = match info.owner {
        Some(od) => {
            let oname = sema
                .structs
                .get(&od)
                .map(|s| s.name.as_str())
                .or_else(|| sema.enums.get(&od).map(|e| e.name.as_str()))
                .or_else(|| sema.distincts.get(&od).map(|d| d.name.as_str()))
                .unwrap_or("");
            if oname.is_empty() { info.name.clone() } else { format!("{oname}.{}", info.name) }
        }
        None => info.name.clone(),
    };
    format!("{pub_kw}{} {qualified}({})", sema.type_name(info.ret), params.join(", "))
}

fn format_symbol_hover(ast: &AstPool, sema: &Sema, sums: &crate::analyzer::Summaries, target: &SymbolTarget) -> String {
    match target {
        SymbolTarget::Local(l) => {
            let info = sema.local(*l);
            let mut_kw = if info.mutable { "mut " } else { "" };
            let kind = if info.is_param { "parameter" } else { "local" };
            format!("```vex\n({kind}) {mut_kw}{} {}\n```", sema.type_name(info.ty), info.name)
        }
        SymbolTarget::Global(g) => {
            let info = sema.global(*g);
            let pub_kw = if info.is_pub { "pub " } else { "" };
            let mut_kw = if info.mutable { "mut " } else { "" };
            append_doc(
                format!("```vex\n{pub_kw}{mut_kw}{} {}\n```", sema.type_name(info.ty), info.name),
                decl_doc(ast, info.decl),
            )
        }
        SymbolTarget::Func(f) => {
            let mut sig = format!("```vex\n{}\n```", format_func_sig(sema, *f));
            // What the function does with its pointer parameters (escape summary, spec: safety-checks).
            let lines = crate::analyzer::describe_summary(sema, sums, *f);
            if !lines.is_empty() {
                sig.push_str("\n\n");
                sig.push_str(&lines.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n"));
            }
            append_doc(sig, func_doc(ast, sema, *f))
        }
        SymbolTarget::Struct(d) => {
            if let Some(s) = sema.structs.get(d) {
                let mut lines = vec![format!("{}struct {} {{", if s.is_pub { "pub " } else { "" }, s.name)];
                for f in &s.fields {
                    lines.push(format!("    {}{} {};", if f.is_pub { "pub " } else { "" }, sema.type_name(f.ty), f.name));
                }
                lines.push("}".into());
                append_doc(format!("```vex\n{}\n```", lines.join("\n")), decl_doc(ast, *d))
            } else {
                String::new()
            }
        }
        SymbolTarget::Field { struct_decl, field_name } => {
            if let Some(s) = sema.structs.get(struct_decl)
                && let Some(f) = s.fields.iter().find(|f| &f.name == field_name)
            {
                append_doc(
                    format!(
                        "```vex\n({}.{}) {}{} {}\n```",
                        s.name,
                        f.name,
                        if f.is_pub { "pub " } else { "" },
                        sema.type_name(f.ty),
                        f.name
                    ),
                    field_doc(ast, *struct_decl, field_name),
                )
            } else {
                String::new()
            }
        }
        SymbolTarget::Enum(d) => {
            if let Some(e) = sema.enums.get(d) {
                let mut lines = vec![format!("{}enum {} {{", if e.is_pub { "pub " } else { "" }, e.name)];
                for v in &e.variants {
                    if v.fields.is_empty() {
                        lines.push(format!("    {},", v.name));
                    } else {
                        let fs: Vec<String> = v.fields.iter().map(|f| format!("{} {}", sema.type_name(f.ty), f.name)).collect();
                        lines.push(format!("    {} {{ {} }},", v.name, fs.join(", ")));
                    }
                }
                lines.push("}".into());
                append_doc(format!("```vex\n{}\n```", lines.join("\n")), decl_doc(ast, *d))
            } else {
                String::new()
            }
        }
        SymbolTarget::Variant { enum_decl, variant_idx } => {
            if let Some(e) = sema.enums.get(enum_decl)
                && let Some(v) = e.variants.get(*variant_idx)
            {
                let sig = if v.fields.is_empty() {
                    format!("```vex\n{}.{} = {}\n```", e.name, v.name, v.discr)
                } else {
                    let fs: Vec<String> = v.fields.iter().map(|f| format!("{} {}", sema.type_name(f.ty), f.name)).collect();
                    format!("```vex\n{}.{} {{ {} }}\n```", e.name, v.name, fs.join(", "))
                };
                append_doc(sig, variant_doc(ast, *enum_decl, *variant_idx))
            } else {
                String::new()
            }
        }
        SymbolTarget::Module(m) => {
            append_doc(
                format!("```vex\nmodule {};\n```", ast.module(*m).dotted()),
                ast.modules.get(m.idx()).and_then(|mm| mm.doc.as_deref()),
            )
        }
    }
}

pub fn span_to_lsp_range(sources: &SourceMap, span: Span) -> Value {
    let sf = sources.get(span.file_id);
    let (start_line, start_col) = sf.offset_to_line_col_utf16(span.start);
    let (end_line, end_col) = sf.offset_to_line_col_utf16(span.end);
    json!({
        "start": { "line": start_line, "character": start_col },
        "end": { "line": end_line, "character": end_col },
    })
}

pub fn span_to_lsp_location(sources: &SourceMap, span: Span) -> Value {
    let sf = sources.get(span.file_id);
    json!({
        "uri": path_to_uri(Path::new(&sf.name)),
        "range": span_to_lsp_range(sources, span),
    })
}

pub fn path_to_uri(path: &Path) -> String {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    let s = abs.to_string_lossy().replace('\\', "/");
    if s.starts_with('/') {
        format!("file://{s}")
    } else {
        format!("file:///{s}")
    }
}

pub fn uri_to_path(uri: &str) -> PathBuf {
    let stripped = uri.strip_prefix("file://").unwrap_or(uri);
    PathBuf::from(percent_decode(stripped))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = ( (bytes[i + 1] as char).to_digit(16), (bytes[i + 2] as char).to_digit(16) )
        {
            out.push(((h << 4) | l) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn paths_equivalent(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

/// Runs the JSON-RPC 2.0 Language Server Protocol loop over `stdin` and `stdout`.
pub fn run_stdio_server() -> Result<(), String> {
    let (sender, messages) = mpsc::sync_channel(32);
    // Keep reading while analysis runs, and let the server wake at the edit deadline without input.
    std::thread::Builder::new().name("vex-lsp-stdin".into()).spawn(move || {
        let stdin = io::stdin();
        let mut reader = BufReader::new(stdin.lock());
        loop {
            let message = match read_rpc_message(&mut reader) {
                Ok(Some(message)) => Ok(message),
                Ok(None) => break,
                Err(error) => {
                    let _ = sender.send(Err(error));
                    break;
                }
            };
            if sender.send(message).is_err() {
                break;
            }
        }
    }).map_err(|error| error.to_string())?;
    let stdout = io::stdout();
    run_server(&messages, &mut stdout.lock())
}

/// Handles RPC messages in order, coalescing edits until the editor needs a fresh snapshot or typing pauses.
fn run_server(messages: &mpsc::Receiver<Result<Value, String>>, writer: &mut impl Write) -> Result<(), String> {
    const EDIT_DELAY: Duration = Duration::from_millis(50);

    let mut state = WorkspaceState::new();
    let mut shutdown_requested = false;
    let mut pending_edit: Option<(PathBuf, Instant)> = None;

    loop {
        let msg = if let Some((path, deadline)) = &pending_edit {
            match messages.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(message) => message?,
                Err(RecvTimeoutError::Timeout) => {
                    state.analyze_workspace(Some(path));
                    publish_all_diagnostics(writer, &mut state)?;
                    pending_edit = None;
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            }
        } else {
            match messages.recv() {
                Ok(message) => message?,
                Err(_) => return Ok(()),
            }
        };
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let id = msg.get("id").cloned();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);

        if matches!(method,
            "textDocument/hover" | "textDocument/definition" | "textDocument/references"
            | "textDocument/completion" | "textDocument/codeAction" | "textDocument/signatureHelp"
            | "textDocument/documentSymbol" | "workspace/symbol" | "textDocument/rename"
            | "textDocument/codeLens"
        ) && let Some((path, _)) = pending_edit.take() {
            state.analyze_workspace(Some(&path));
            publish_all_diagnostics(writer, &mut state)?;
        }

        match method {
            "initialize" => {
                if let Some(root_uri) = params.get("rootUri").and_then(Value::as_str) {
                    state.root_dir = Some(uri_to_path(root_uri));
                } else if let Some(root_path) = params.get("rootPath").and_then(Value::as_str) {
                    state.root_dir = Some(PathBuf::from(root_path));
                }
                let result = json!({
                    "capabilities": {
                        "textDocumentSync": {
                            "openClose": true,
                            "change": 1, // Full sync
                            "save": { "includeText": true }
                        },
                        "hoverProvider": true,
                        "definitionProvider": true,
                        "referencesProvider": true,
                        "completionProvider": {
                            "triggerCharacters": [".", "@"]
                        },
                        "signatureHelpProvider": {
                            "triggerCharacters": ["(", ","]
                        },
                        "codeActionProvider": { "codeActionKinds": ["quickfix"] },
                        "documentSymbolProvider": true,
                        "workspaceSymbolProvider": true,
                        "renameProvider": true,
                        "codeLensProvider": {
                            "resolveProvider": false
                        },
                        "documentFormattingProvider": true,
                        "documentRangeFormattingProvider": true,
                        "documentOnTypeFormattingProvider": {
                            "firstTriggerCharacter": "}",
                            "moreTriggerCharacter": ["\n", ";"]
                        }
                    },
                    "serverInfo": {
                        "name": "vex-lsp",
                        "version": env!("CARGO_PKG_VERSION"),
                    }
                });
                if let Some(req_id) = id {
                    write_rpc_response(writer, req_id, result)?;
                }
            }
            "initialized" => {}
            "shutdown" => {
                shutdown_requested = true;
                pending_edit = None;
                if let Some(req_id) = id {
                    write_rpc_response(writer, req_id, Value::Null)?;
                }
            }
            "exit" => {
                if shutdown_requested {
                    return Ok(());
                } else {
                    return Err("exit notification received before shutdown request".into());
                }
            }
            "textDocument/didOpen" => {
                if let Some(td) = params.get("textDocument")
                    && let (Some(uri), Some(text)) = (td.get("uri").and_then(Value::as_str), td.get("text").and_then(Value::as_str))
                {
                    let path = uri_to_path(uri);
                    state.overlays.insert(path.clone(), text.to_string());
                    state.published_diagnostics.remove(&path_to_uri(&path));
                    pending_edit = None;
                    state.analyze_workspace(Some(&path));
                    publish_all_diagnostics(writer, &mut state)?;
                }
            }
            "textDocument/didChange" => {
                if let Some(td) = params.get("textDocument")
                    && let Some(uri) = td.get("uri").and_then(Value::as_str)
                    && let Some(changes) = params.get("contentChanges").and_then(Value::as_array)
                    && let Some(last_change) = changes.last()
                    && let Some(text) = last_change.get("text").and_then(Value::as_str)
                {
                    let path = uri_to_path(uri);
                    state.overlays.insert(path.clone(), text.to_string());
                    pending_edit = Some((path, Instant::now() + EDIT_DELAY));
                }
            }
            "textDocument/didSave" => {
                if let Some(td) = params.get("textDocument")
                    && let Some(uri) = td.get("uri").and_then(Value::as_str)
                {
                    let path = uri_to_path(uri);
                    if let Some(text) = params.get("text").and_then(Value::as_str) {
                        state.overlays.insert(path.clone(), text.to_string());
                    }
                    pending_edit = None;
                    state.analyze_workspace(Some(&path));
                    publish_all_diagnostics(writer, &mut state)?;
                }
            }
            "textDocument/didClose" => {
                if let Some(td) = params.get("textDocument")
                    && let Some(uri) = td.get("uri").and_then(Value::as_str)
                {
                    let path = uri_to_path(uri);
                    state.overlays.remove(&path);
                }
            }
            "textDocument/hover" => {
                let res = extract_doc_pos(&params)
                    .and_then(|(path, line, col)| state.hover(&path, line, col))
                    .unwrap_or(Value::Null);
                if let Some(req_id) = id {
                    write_rpc_response(writer, req_id, res)?;
                }
            }
            "textDocument/definition" => {
                let res = extract_doc_pos(&params)
                    .and_then(|(path, line, col)| state.definition(&path, line, col))
                    .unwrap_or(Value::Null);
                if let Some(req_id) = id {
                    write_rpc_response(writer, req_id, res)?;
                }
            }
            "textDocument/references" => {
                let include_decl = params
                    .get("context")
                    .and_then(|c| c.get("includeDeclaration"))
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let res = extract_doc_pos(&params)
                    .map(|(path, line, col)| Value::Array(state.references(&path, line, col, include_decl)))
                    .unwrap_or_else(|| Value::Array(Vec::new()));
                if let Some(req_id) = id {
                    write_rpc_response(writer, req_id, res)?;
                }
            }
            "textDocument/completion" => {
                let items = extract_doc_pos(&params)
                    .map(|(path, line, col)| state.completion(&path, line, col))
                    .unwrap_or_default();
                if let Some(req_id) = id {
                    write_rpc_response(writer, req_id, json!({ "isIncomplete": false, "items": items }))?;
                }
            }
            "textDocument/codeAction" => {
                let actions = extract_doc_uri(&params).map(|path| state.code_actions(&path, &params)).unwrap_or_default();
                if let Some(req_id) = id {
                    write_rpc_response(writer, req_id, json!(actions))?;
                }
            }
            "textDocument/signatureHelp" => {
                let res = extract_doc_pos(&params)
                    .and_then(|(path, line, col)| state.signature_help(&path, line, col))
                    .unwrap_or(Value::Null);
                if let Some(req_id) = id {
                    write_rpc_response(writer, req_id, res)?;
                }
            }
            "textDocument/documentSymbol" => {
                let res = extract_doc_uri(&params)
                    .map(|path| Value::Array(state.document_symbols(&path)))
                    .unwrap_or_else(|| Value::Array(Vec::new()));
                if let Some(req_id) = id {
                    write_rpc_response(writer, req_id, res)?;
                }
            }
            "workspace/symbol" => {
                let q = params.get("query").and_then(Value::as_str).unwrap_or("");
                let res = Value::Array(state.workspace_symbols(q));
                if let Some(req_id) = id {
                    write_rpc_response(writer, req_id, res)?;
                }
            }
            "textDocument/rename" => {
                let new_name = params.get("newName").and_then(Value::as_str).unwrap_or("");
                let res = extract_doc_pos(&params)
                    .and_then(|(path, line, col)| state.rename(&path, line, col, new_name))
                    .unwrap_or(Value::Null);
                if let Some(req_id) = id {
                    write_rpc_response(writer, req_id, res)?;
                }
            }
            "textDocument/codeLens" => {
                let res = extract_doc_uri(&params)
                    .map(|path| Value::Array(state.code_lenses(&path)))
                    .unwrap_or_else(|| Value::Array(Vec::new()));
                if let Some(req_id) = id {
                    write_rpc_response(writer, req_id, res)?;
                }
            }
            "textDocument/formatting" => {
                let opts = extract_format_options(&params);
                let res = extract_doc_uri(&params)
                    .map(|path| Value::Array(state.format_document(&path, opts)))
                    .unwrap_or_else(|| Value::Array(Vec::new()));
                if let Some(req_id) = id {
                    write_rpc_response(writer, req_id, res)?;
                }
            }
            "textDocument/rangeFormatting" => {
                let opts = extract_format_options(&params);
                let start_line = params.pointer("/range/start/line").and_then(Value::as_u64).unwrap_or(0) as u32;
                let end_line = params.pointer("/range/end/line").and_then(Value::as_u64).unwrap_or(start_line as u64) as u32;
                let res = extract_doc_uri(&params)
                    .map(|path| Value::Array(state.format_range(&path, start_line, end_line, opts)))
                    .unwrap_or_else(|| Value::Array(Vec::new()));
                if let Some(req_id) = id {
                    write_rpc_response(writer, req_id, res)?;
                }
            }
            "textDocument/onTypeFormatting" => {
                let opts = extract_format_options(&params);
                let ch = params.get("ch").and_then(Value::as_str).unwrap_or("");
                let res = extract_doc_pos(&params)
                    .map(|(path, line, _col)| Value::Array(state.format_on_type(&path, line, ch, opts)))
                    .unwrap_or_else(|| Value::Array(Vec::new()));
                if let Some(req_id) = id {
                    write_rpc_response(writer, req_id, res)?;
                }
            }
            _ => {
                if let Some(req_id) = id {
                    write_rpc_error(writer, req_id, -32601, &format!("method not found: {method}"))?;
                }
            }
        }
    }
}

fn extract_doc_uri(params: &Value) -> Option<PathBuf> {
    let uri = params.get("textDocument")?.get("uri")?.as_str()?;
    Some(uri_to_path(uri))
}

fn extract_doc_pos(params: &Value) -> Option<(PathBuf, u32, u32)> {
    let path = extract_doc_uri(params)?;
    let pos = params.get("position")?;
    let line = pos.get("line")?.as_u64()? as u32;
    let col = pos.get("character")?.as_u64()? as u32;
    Some((path, line, col))
}

fn extract_format_options(params: &Value) -> FormatOptions {
    let mut opts = FormatOptions::default();
    if let Some(o) = params.get("options") {
        if let Some(ts) = o.get("tabSize").and_then(Value::as_u64) {
            opts.indent_size = (ts as usize).clamp(1, 16);
        }
        if let Some(sp) = o.get("insertSpaces").and_then(Value::as_bool) {
            opts.insert_spaces = sp;
        }
    }
    opts
}

fn line_edits_to_lsp(text: &str, edits: Vec<LineEdit>) -> Vec<Value> {
    let lines: Vec<&str> = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    edits
        .into_iter()
        .map(|e| {
            let end_col = lines
                .get(e.line as usize)
                .map(|l| l.chars().map(char::len_utf16).sum::<usize>() as u32)
                .unwrap_or(0);
            json!({
                "range": {
                    "start": { "line": e.line, "character": 0 },
                    "end": { "line": e.line, "character": end_col },
                },
                "newText": e.new_text,
            })
        })
        .collect()
}

/// Sends changed diagnostic lists and clears diagnostics for files that left the analysis.
fn publish_all_diagnostics(writer: &mut impl Write, state: &mut WorkspaceState) -> Result<(), String> {
    let current = state.collect_diagnostics();
    let previous = &state.published_diagnostics;
    let empty = Vec::new();
    let removed = previous.keys().filter(|uri| !current.contains_key(*uri)).map(|uri| (uri, &empty));
    for (uri, diagnostics) in current.iter().chain(removed) {
        if previous.get(uri) == Some(diagnostics) {
            continue;
        }
        let notif = json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": uri,
                "diagnostics": diagnostics,
            }
        });
        write_rpc_message(writer, &notif)?;
    }
    state.published_diagnostics = current;
    Ok(())
}

pub fn read_rpc_message(reader: &mut impl BufRead) -> Result<Option<Value>, String> {
    let mut content_length: Option<usize> = None;
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            if content_length.is_some() {
                break;
            }
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(':')
            && k.trim().eq_ignore_ascii_case("Content-Length")
        {
            content_length = v.trim().parse::<usize>().ok();
        }
    }
    let len = content_length.ok_or_else(|| "missing Content-Length header".to_string())?;
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf).map_err(|e| e.to_string())?;
    serde_json::from_slice(&buf).map(Some).map_err(|e| format!("invalid JSON-RPC payload: {e}"))
}

pub fn write_rpc_message(writer: &mut impl Write, msg: &Value) -> Result<(), String> {
    let body = serde_json::to_vec(msg).map_err(|e| e.to_string())?;
    write!(writer, "Content-Length: {}\r\n\r\n", body.len()).map_err(|e| e.to_string())?;
    writer.write_all(&body).map_err(|e| e.to_string())?;
    writer.flush().map_err(|e| e.to_string())
}

fn write_rpc_response(writer: &mut impl Write, id: Value, result: Value) -> Result<(), String> {
    write_rpc_message(
        writer,
        &json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result,
        }),
    )
}

fn write_rpc_error(writer: &mut impl Write, id: Value, code: i32, message: &str) -> Result<(), String> {
    write_rpc_message(
        writer,
        &json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": code,
                "message": message,
            }
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A burst skips intermediate diagnostics, and semantic requests see the latest buffer.
    #[test]
    fn lsp_coalesces_edits_and_publishes_only_changed_diagnostics() {
        let uri = path_to_uri(&std::env::temp_dir().join("vex-lsp-edit-burst/src/main.vx"));
        let initial = "module main; int main() { return missing; }";
        let intermediate = "module main; int main() { return different_missing; }";
        let latest = "module main; int latest() { return 1; } int main() { return latest(); }";
        let (sender, messages) = mpsc::channel();
        for request in [
            json!({"method": "textDocument/didOpen", "params": {"textDocument": {"uri": uri, "text": initial}}}),
            json!({"method": "textDocument/didChange", "params": {"textDocument": {"uri": uri}, "contentChanges": [{"text": intermediate}]}}),
            json!({"method": "textDocument/didChange", "params": {"textDocument": {"uri": uri}, "contentChanges": [{"text": latest}]}}),
            json!({"method": "textDocument/documentSymbol", "id": 1, "params": {"textDocument": {"uri": uri}}}),
            json!({"method": "textDocument/didChange", "params": {"textDocument": {"uri": uri}, "contentChanges": [{"text": format!("{latest}\n// comment")}]}}),
            json!({"method": "textDocument/documentSymbol", "id": 2, "params": {"textDocument": {"uri": uri}}}),
            json!({"method": "shutdown", "id": 3}),
            json!({"method": "exit"}),
        ] {
            sender.send(Ok(request)).unwrap();
        }
        let mut output = Vec::new();
        run_server(&messages, &mut output).unwrap();
        let mut reader = output.as_slice();
        let mut responses = Vec::new();
        while let Some(response) = read_rpc_message(&mut reader).unwrap() {
            responses.push(response);
        }
        assert_eq!(responses.len(), 5, "{responses:?}");
        assert_eq!(responses[0]["params"]["diagnostics"][0]["code"], "E0425");
        assert_eq!(responses[1]["params"]["diagnostics"], json!([]));
        for response in &responses[2..4] {
            let symbols = response["result"].as_array().unwrap();
            assert!(symbols.iter().any(|symbol| symbol["name"] == "latest"));
        }
    }
}
