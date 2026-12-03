//! Auto-import for the language server: an index of the public items of every importable module (loaded
//! by the program or only present on disk under the package / dependency roots), and the text edit that
//! adds `import a.b.Item;` to a file. Used by completion (`additionalTextEdits`) and by the quick fix
//! for "cannot find type / value / function" diagnostics.

use crate::ast::{AstPool, DeclKind};
use crate::binder::{Item, Sema};
use crate::diagnostics::Diagnostics;
use crate::driver::LspAnalysis;
use crate::span::FileId;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// LSP `CompletionItemKind` values used for items.
const KIND_FUNCTION: u32 = 3;
const KIND_VARIABLE: u32 = 6;
const KIND_INTERFACE: u32 = 8;
const KIND_MODULE: u32 = 9;
const KIND_ENUM: u32 = 13;
const KIND_STRUCT: u32 = 22;

/// A public item (`import <module>.<name>;`) or module (`import <module>;`) that can be brought into scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportCandidate {
    /// Identifier brought into scope: the item's name, or the module's last path segment when `is_module` is true.
    pub name: String,
    /// Dotted module path as written in an `import` (`std.mem.heap_allocator`, `std.collections.list`).
    pub module: String,
    /// LSP completion item kind.
    pub kind: u32,
    /// `true` for a whole-module import (`import <module>;`), `false` for an item import (`import <module>.<name>;`).
    pub is_module: bool,
}

impl ImportCandidate {
    /// The dotted path to insert into `import <path>;`.
    pub fn import_path(&self) -> String {
        if self.is_module {
            self.module.clone()
        } else {
            format!("{}.{}", self.module, self.name)
        }
    }
}

/// Public items of one module file on disk: (module path from its `module` line, items).
type FileItems = Option<(String, Vec<(String, u32)>)>;

/// Per-file cache of the public items of modules the program does not load (keyed by path, refreshed when
/// the file's modification time changes).
#[derive(Default)]
pub struct ImportIndex {
    files: RefCell<HashMap<PathBuf, (Option<SystemTime>, FileItems)>>,
}

impl ImportIndex {
    /// Every importable module and public item: loaded modules (from `Sema`) plus `.vx` files under
    /// the dependency roots, the current package, and the entry's directory that the program does not import yet.
    pub fn candidates(&self, analysis: &LspAnalysis, overlays: &HashMap<PathBuf, String>) -> Vec<ImportCandidate> {
        let mut out = Vec::new();
        let mut loaded: HashSet<&str> = HashSet::new();
        for (dotted, &mid) in &analysis.module_by_path {
            loaded.insert(dotted.as_str());
            if dotted != "main"
                && let Some(last) = dotted.rsplit('.').next()
                && !last.is_empty()
            {
                out.push(ImportCandidate {
                    name: last.to_string(),
                    module: dotted.clone(),
                    kind: KIND_MODULE,
                    is_module: true,
                });
            }
            for (name, kind) in loaded_pub_items(&analysis.sema, mid) {
                out.push(ImportCandidate { name, module: dotted.clone(), kind, is_module: false });
            }
        }
        let mut roots: Vec<(PathBuf, String, bool)> = analysis.package_roots.iter().map(|(name, root)| (root.clone(), name.clone(), true)).collect();
        roots.sort();
        if let Some(pkg) = &analysis.package_name {
            roots.push((analysis.root_dir.clone(), pkg.clone(), true));
        }
        roots.push((analysis.root_dir.clone(), String::new(), false));
        let mut files = Vec::new();
        for (root, prefix, is_pkg) in &roots {
            collect_files(root, prefix, *is_pkg, 0, &mut files);
        }
        for (path, dotted) in files {
            if loaded.contains(dotted.as_str()) {
                continue;
            }
            let Some((module, items)) = self.file_items(&path, overlays) else { continue };
            if module != dotted {
                continue;
            }
            if dotted != "main"
                && let Some(last) = dotted.rsplit('.').next()
                && !last.is_empty()
            {
                out.push(ImportCandidate {
                    name: last.to_string(),
                    module: dotted.clone(),
                    kind: KIND_MODULE,
                    is_module: true,
                });
            }
            for (name, kind) in items {
                out.push(ImportCandidate { name, module: dotted.clone(), kind, is_module: false });
            }
        }
        out.sort_by(|a, b| (&a.name, &a.module, a.is_module).cmp(&(&b.name, &b.module, b.is_module)));
        out.dedup();
        out
    }

    fn file_items(&self, path: &Path, overlays: &HashMap<PathBuf, String>) -> FileItems {
        if let Some(text) = overlays.get(path) {
            return parse_pub_items(text);
        }
        let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        if let Some((t, items)) = self.files.borrow().get(path)
            && *t == mtime
        {
            return items.clone();
        }
        let items = std::fs::read_to_string(path).ok().and_then(|text| parse_pub_items(&text));
        self.files.borrow_mut().insert(path.to_path_buf(), (mtime, items.clone()));
        items
    }
}

/// Public items a loaded module declares itself (not the ones it imports).
fn loaded_pub_items(sema: &Sema, m: crate::ast::ModuleId) -> Vec<(String, u32)> {
    let Some(items) = sema.module_items.get(m.idx()) else { return Vec::new() };
    let mut out = Vec::new();
    for (name, &it) in items {
        let kind = match it {
            Item::Func(f) if sema.func(f).is_pub && sema.func(f).module == Some(m) && sema.func(f).self_kind.is_none() => KIND_FUNCTION,
            Item::Struct(d) if sema.structs[&d].is_pub && sema.structs[&d].module == m => KIND_STRUCT,
            Item::Enum(d) if sema.enums[&d].is_pub && sema.enums[&d].module == m => KIND_ENUM,
            Item::Global(g) if sema.global(g).is_pub && sema.global(g).module == m => KIND_VARIABLE,
            Item::Iface(d) if sema.ifaces[&d].is_pub && sema.ifaces[&d].module == m => KIND_INTERFACE,
            Item::Attr(d) if sema.attributes[&d].is_pub && sema.attributes[&d].module == m => KIND_STRUCT,
            _ => continue,
        };
        out.push((name.clone(), kind));
    }
    out
}

/// `.vx` files below `dir` with the module path an `import` would use for them. A package root's
/// `lib.vx` is the package itself; `main.vx` at a root is an entry point, not a module.
fn collect_files(dir: &Path, prefix: &str, is_pkg_root: bool, depth: u32, out: &mut Vec<(PathBuf, String)>) {
    if depth > 8 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    let join = |name: &str| if prefix.is_empty() { name.to_string() } else { format!("{prefix}.{name}") };
    for p in entries {
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
        if name.starts_with('.') || name == "target" || name == "node_modules" {
            continue;
        }
        let ident = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if p.is_dir() {
            if ident(name) {
                collect_files(&p, &join(name), false, depth + 1, out);
            }
        } else if let Some(stem) = name.strip_suffix(".vx")
            && ident(stem)
        {
            if depth == 0 && stem == "main" {
                continue;
            }
            if depth == 0 && is_pkg_root && stem == "lib" {
                out.push((p.clone(), prefix.to_string()));
                continue;
            }
            out.push((p.clone(), join(stem)));
        }
    }
}

/// The `module` path and public top-level items of a source file (parsed on its own, errors ignored).
fn parse_pub_items(text: &str) -> FileItems {
    let mut diags = Diagnostics::default();
    let mut pool = AstPool::default();
    let tokens = crate::lexer::lex(FileId(0), text, &mut diags);
    let m = crate::parser::parse_module(tokens, &mut pool, &mut diags)?;
    let module = pool.module(m).dotted();
    let mut items = Vec::new();
    for &d in &pool.module(m).decls {
        let decl = pool.decl(d);
        if !decl.is_pub {
            continue;
        }
        let kind = match &decl.kind {
            DeclKind::Func { owner: None, params, .. } if params.first().is_none_or(|p| !p.is_self) => KIND_FUNCTION,
            DeclKind::Struct { .. } | DeclKind::Attribute { .. } => KIND_STRUCT,
            DeclKind::Enum { .. } => KIND_ENUM,
            DeclKind::Interface { .. } => KIND_INTERFACE,
            DeclKind::Global { .. } => KIND_VARIABLE,
            _ => continue,
        };
        if let Some(name) = decl.name() {
            items.push((name.name.clone(), kind));
        }
    }
    Some((module, items))
}

/// LSP `TextEdit` adding `import <path>;` to `text`: after the last top-level `import` line, else
/// after the `module` line (and its `@if(...);` guard) followed by a blank line.
pub fn import_edit(text: &str, path: &str) -> Value {
    let lines: Vec<&str> = text.lines().collect();
    let stmt = format!("import {path};");
    let last_import = lines.iter().rposition(|l| l.starts_with("import ") || l.starts_with("pub import "));
    let (line, new_text) = match last_import {
        Some(i) => (i + 1, format!("{stmt}\n")),
        None => {
            let mut i = lines.iter().position(|l| l.trim_start().starts_with("module ")).map_or(0, |i| i + 1);
            if lines.get(i).is_some_and(|l| l.trim_start().starts_with("@if")) {
                i += 1;
            }
            (i, format!("\n{stmt}\n"))
        }
    };
    json!({
        "range": { "start": { "line": line, "character": 0 }, "end": { "line": line, "character": 0 } },
        "newText": new_text,
    })
}

/// The name in a "cannot find type `X`" / "cannot find value `X`" / "cannot find function `X`" message.
pub fn unresolved_name(code: &str, message: &str) -> Option<String> {
    if !matches!(code, "E0412" | "E0425") || !message.starts_with("cannot find ") || message.contains(" in module ") || message.contains(" in C header ") {
        return None;
    }
    let start = message.find('`')? + 1;
    let len = message[start..].find('`')?;
    Some(message[start..start + len].to_string())
}
