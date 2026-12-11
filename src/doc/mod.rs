//! Documentation generator (`vex doc`, `vmm doc`): parses every module of a package without binding it
//! (so every `@if` variant is documented, whatever the host), groups the items and their methods, resolves
//! names for cross-links, and renders one self-contained HTML page (`html.rs`). Doc comments are Markdown
//! (`markdown.rs`); code is highlighted with the real lexer (`highlight.rs`). `doctest.rs` reuses the
//! loaded set to turn ```` ```vex ```` snippets into tests.

pub mod guides;
pub mod highlight;
pub mod html;
pub mod markdown;
pub mod query;
pub mod spec;
pub mod tutorial;

use crate::ast::{AstPool, DeclId, DeclKind, ModuleId, TypeExprId, TypeExprKind};
use crate::diagnostics::Diagnostics;
use crate::span::{FileId, SourceMap, Span};
use crate::{lexer, parser};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// What to document and how to title the page.
#[derive(Clone, Debug, Default)]
pub struct DocOptions {
    /// Page title (the package name, or `std`).
    pub title: String,
    /// Package version shown next to the title.
    pub version: Option<String>,
    /// Also document non-`pub` items and fields (`--private`).
    pub private: bool,
    /// Links to related pages (other packages, interactive demos), shown in the sidebar and on the home page.
    pub links: Vec<DocLink>,
}

/// A link to a page outside this one (`vex docs --link TITLE=HREF[=SUMMARY]`).
#[derive(Clone, Debug, Default)]
pub struct DocLink {
    pub title: String,
    /// URL or path, relative to the page.
    pub href: String,
    /// One line shown next to the link on the home page (may be empty).
    pub summary: String,
}

impl DocLink {
    /// Parses `TITLE=HREF` or `TITLE=HREF=SUMMARY`.
    pub fn parse(spec: &str) -> Result<DocLink, String> {
        let mut parts = spec.splitn(3, '=');
        let title = parts.next().unwrap_or("").trim();
        let href = parts.next().unwrap_or("").trim();
        if title.is_empty() || href.is_empty() {
            return Err(format!("invalid link `{spec}`: expected TITLE=HREF[=SUMMARY]"));
        }
        Ok(DocLink { title: title.to_string(), href: href.to_string(), summary: parts.next().unwrap_or("").trim().to_string() })
    }
}

/// Kind of a documented item, in the order the page lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ItemKind {
    Struct,
    Enum,
    Interface,
    Attribute,
    Function,
    Constant,
    Context,
}

impl ItemKind {
    /// Section heading on the module page.
    pub fn heading(self) -> &'static str {
        match self {
            ItemKind::Struct => "Structs",
            ItemKind::Enum => "Enums",
            ItemKind::Interface => "Interfaces",
            ItemKind::Attribute => "Attributes",
            ItemKind::Function => "Functions",
            ItemKind::Constant => "Globals",
            ItemKind::Context => "Context",
        }
    }

    /// Short label used in the search index and badges.
    pub fn label(self) -> &'static str {
        match self {
            ItemKind::Struct => "struct",
            ItemKind::Enum => "enum",
            ItemKind::Interface => "interface",
            ItemKind::Attribute => "attribute",
            ItemKind::Function => "fn",
            ItemKind::Constant => "global",
            ItemKind::Context => "context",
        }
    }

    fn is_type(self) -> bool {
        matches!(self, ItemKind::Struct | ItemKind::Enum | ItemKind::Interface)
    }
}

/// One documented item. Declarations of the same name in different `@if` branches are one item with several
/// `decls` (variants); methods (`self`-first functions) hang off the type they belong to.
#[derive(Clone, Debug)]
pub struct DocItem {
    pub name: String,
    pub kind: ItemKind,
    pub decls: Vec<DeclId>,
    pub methods: Vec<DocItem>,
}

/// A documented module: its items in source order.
#[derive(Clone, Debug)]
pub struct DocModule {
    pub id: ModuleId,
    pub name: String,
    pub file: FileId,
    pub items: Vec<DocItem>,
    /// Names brought into scope by `import`s: name -> module index (`import a.b;`) or (module index, item).
    scope: HashMap<String, Target>,
    /// Modules glob-imported with `import a.b.*;`.
    globs: Vec<usize>,
}

#[derive(Clone, Debug)]
enum Target {
    Module(usize),
    Item(usize, String),
}

/// Every parsed module of a package plus what the renderer and doc tests need.
pub struct DocSet {
    pub options: DocOptions,
    pub ast: AstPool,
    pub sources: SourceMap,
    /// Display path of each source file (relative to the package root), indexed by `FileId`.
    pub file_paths: Vec<String>,
    /// Modules sorted by dotted name.
    pub modules: Vec<DocModule>,
    /// Parse errors and warnings (files that fail to parse are skipped).
    pub diags: Diagnostics,
    /// Every anchor the page defines, so links are only made to documented things.
    anchors: HashSet<String>,
    /// What functions do with their pointer parameters (escape summaries), keyed `module:Item` /
    /// `module:Type.method`; filled by the caller with [`crate::driver::doc_summaries`].
    pub summaries: HashMap<String, Vec<String>>,
}

/// Anchor of a module section.
pub fn module_anchor(module: &str) -> String {
    format!("m:{module}")
}

/// Anchor of an item, or of a member (`Type.method`, `Enum.Variant`, `Struct.field`).
pub fn item_anchor(module: &str, path: &str) -> String {
    format!("i:{module}.{path}")
}

/// Anchor of a line in a source file view.
pub fn source_anchor(file: &str, line: u32) -> String {
    format!("src:{file}:{line}")
}

/// Every `.vx` file under `dir`, recursively, sorted.
pub fn collect_vx_files(dir: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
        paths.sort();
        for p in paths {
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().and_then(|e| e.to_str()) == Some("vx") {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, &mut out);
    out
}

/// Parses the files (no binding, so every @if branch is kept) and builds the documented items, scopes and anchors;
/// parse errors land in `diags`.
impl DocSet {
    /// Parses `files` (`(path, display name)`) with `read`; files that cannot be read or parsed are reported
    /// in `diags` and skipped. Two files declaring the same module keep the first.
    pub fn load(files: &[(PathBuf, String)], read: &dyn Fn(&Path) -> Option<String>, options: DocOptions) -> DocSet {
        let mut ast = AstPool::default();
        let mut sources = SourceMap::default();
        let mut diags = Diagnostics::default();
        let mut file_paths = Vec::new();
        let mut parsed: Vec<(ModuleId, FileId)> = Vec::new();
        let mut seen = HashSet::new();
        for (path, display) in files {
            let Some(text) = read(path) else {
                let file = sources.add(display.clone(), "");
                file_paths.push(display.clone());
                diags.push(crate::diagnostics::Diagnostic::error("E0001", format!("cannot read source file `{}`", path.display()), Span::new(file, 0, 0), "file not found"));
                continue;
            };
            let file = sources.add(display.clone(), text);
            file_paths.push(display.clone());
            let mut file_diags = Diagnostics::default();
            let tokens = lexer::lex(file, &sources.get(file).text, &mut file_diags);
            let module = parser::parse_module(tokens, &mut ast, &mut file_diags);
            let failed = file_diags.has_errors();
            diags.list.extend(file_diags.list);
            if let Some(m) = module.filter(|_| !failed)
                && seen.insert(ast.module(m).dotted())
            {
                parsed.push((m, file));
            }
        }
        let mut set = DocSet { options, ast, sources, file_paths, modules: Vec::new(), diags, anchors: HashSet::new(), summaries: HashMap::new() };
        for (m, file) in parsed {
            let items = set.collect_items(m);
            set.modules.push(DocModule { id: m, name: set.ast.module(m).dotted(), file, items, scope: HashMap::new(), globs: Vec::new() });
        }
        set.modules.sort_by(|a, b| {
            let a_std = a.name == "std" || a.name.starts_with("std.");
            let b_std = b.name == "std" || b.name.starts_with("std.");
            b_std.cmp(&a_std).then_with(|| a.name.cmp(&b.name))
        });
        for mi in 0..set.modules.len() {
            set.build_scope(mi);
        }
        set.anchors = set.collect_anchors();
        set
    }

    /// Whether a declaration is shown: `pub`, or anything with `--private`.
    fn visible(&self, is_pub: bool) -> bool {
        is_pub || self.options.private
    }

    /// The documented items of module `m`, grouping `@if` variants and attaching methods to their types.
    fn collect_items(&self, m: ModuleId) -> Vec<DocItem> {
        let mut items: Vec<DocItem> = Vec::new();
        let mut methods: Vec<(String, DocItem)> = Vec::new();
        for &d in &self.ast.module(m).decls {
            let decl = self.ast.decl(d);
            if !self.visible(decl.is_pub) {
                continue;
            }
            let (name, kind) = match &decl.kind {
                DeclKind::Func { owner, name, params, .. } => {
                    let recv = owner
                        .as_ref()
                        .map(|o| o.name.clone())
                        .or_else(|| params.first().filter(|p| p.is_self).and_then(|p| self.receiver_name(p.binding.ty)));
                    if let Some(recv) = recv {
                        let item = DocItem { name: name.name.clone(), kind: ItemKind::Function, decls: vec![d], methods: Vec::new() };
                        match methods.iter_mut().find(|(r, it)| *r == recv && it.name == item.name) {
                            Some((_, it)) => it.decls.push(d),
                            None => methods.push((recv, item)),
                        }
                        continue;
                    }
                    (name.name.clone(), ItemKind::Function)
                }
                DeclKind::Struct { name, .. } => (name.name.clone(), ItemKind::Struct),
                DeclKind::Enum { name, .. } => (name.name.clone(), ItemKind::Enum),
                DeclKind::Distinct { name, .. } => (name.name.clone(), ItemKind::Struct),
                DeclKind::Interface { name, .. } => (name.name.clone(), ItemKind::Interface),
                DeclKind::Attribute { name, .. } => (name.name.clone(), ItemKind::Attribute),
                DeclKind::Global { binding, .. } => (binding.name.name.clone(), ItemKind::Constant),
                DeclKind::Context { .. } => ("ctx".to_string(), ItemKind::Context),
                DeclKind::Test { .. } | DeclKind::StaticAssert { .. } | DeclKind::Import { .. } | DeclKind::CImport { .. } | DeclKind::CppImport { .. } => continue,
            };
            match items.iter_mut().find(|it| it.name == name && it.kind == kind) {
                Some(it) => it.decls.push(d),
                None => items.push(DocItem { name, kind, decls: vec![d], methods: Vec::new() }),
            }
        }
        for (recv, method) in methods {
            match items.iter_mut().find(|it| it.kind.is_type() && it.name == recv) {
                Some(owner) => owner.methods.push(method),
                // A method of a type from another module (or a hidden one) is listed as a function.
                None => match items.iter_mut().find(|it| it.kind == ItemKind::Function && it.name == method.name) {
                    Some(it) => it.decls.extend(method.decls),
                    None => items.push(method),
                },
            }
        }
        items
    }

    /// The struct/enum name of a method receiver type (`T`, `T*`, `mut T*`, `T<A>`).
    fn receiver_name(&self, t: TypeExprId) -> Option<String> {
        match &self.ast.ty(t).kind {
            TypeExprKind::Named(path) | TypeExprKind::Generic { path, .. } if path.len() == 1 => Some(path[0].name.clone()),
            TypeExprKind::Ptr { inner, .. } | TypeExprKind::Mut(inner) => self.receiver_name(*inner),
            _ => None,
        }
    }

    fn module_index(&self, dotted: &str) -> Option<usize> {
        self.modules.binary_search_by(|m| m.name.as_str().cmp(dotted)).ok()
    }

    fn find_item(&self, mi: usize, name: &str) -> Option<&DocItem> {
        self.modules[mi].items.iter().find(|it| it.name == name && it.kind != ItemKind::Context)
    }

    /// Records what each `import` of module `mi` brings into scope (only targets that are documented).
    fn build_scope(&mut self, mi: usize) {
        let mut scope = HashMap::new();
        let mut globs = Vec::new();
        for &d in &self.ast.module(self.modules[mi].id).decls {
            let DeclKind::Import { path, glob, alias } = &self.ast.decl(d).kind else { continue };
            let segs: Vec<&str> = path.iter().map(|i| i.name.as_str()).collect();
            if glob.is_some() {
                globs.extend(self.module_index(&segs.join(".")));
                continue;
            }
            let bound = alias.as_ref().unwrap_or_else(|| path.last().unwrap()).name.clone();
            if let Some(target) = self.module_index(&segs.join(".")) {
                scope.insert(bound, Target::Module(target));
            } else if let Some(parent) = self.module_index(&segs[..segs.len() - 1].join(".")) {
                scope.insert(bound, Target::Item(parent, segs[segs.len() - 1].to_string()));
            }
        }
        self.modules[mi].scope = scope;
        self.modules[mi].globs = globs;
    }

    fn collect_anchors(&self) -> HashSet<String> {
        let mut anchors = HashSet::new();
        for m in &self.modules {
            anchors.insert(module_anchor(&m.name));
            for it in &m.items {
                anchors.insert(item_anchor(&m.name, &it.name));
                for member in self.members(it) {
                    anchors.insert(item_anchor(&m.name, &format!("{}.{member}", it.name)));
                }
            }
        }
        anchors
    }

    /// Names of the documented members of an item: methods, enum variants, visible fields.
    fn members(&self, it: &DocItem) -> Vec<String> {
        let mut out: Vec<String> = it.methods.iter().map(|m| m.name.clone()).collect();
        for &d in &it.decls {
            match &self.ast.decl(d).kind {
                DeclKind::Struct { fields, .. } | DeclKind::Attribute { fields, .. } => {
                    out.extend(fields.iter().filter(|f| self.visible(f.is_pub)).map(|f| f.name.name.clone()));
                }
                DeclKind::Enum { variants, .. } => out.extend(variants.iter().map(|v| v.name.name.clone())),
                DeclKind::Interface { methods, .. } => out.extend(methods.iter().map(|m| m.name.name.clone())),
                DeclKind::Context { fields, .. } => out.extend(fields.iter().map(|f| f.name.name.clone())),
                _ => {}
            }
        }
        out
    }

    /// Resolves a name path written in module `mi` (`List`, `io.Writer`, `std.fs.File`, `Option.None`,
    /// `List.push`) to the anchor of a documented module, item or member.
    pub fn resolve(&self, mi: usize, path: &[&str]) -> Option<String> {
        let (first, rest) = path.split_first()?;
        let module = &self.modules[mi];
        let start: Option<Target> = if let Some(t) = module.scope.get(*first) {
            Some(t.clone())
        } else if self.find_item(mi, first).is_some() {
            Some(Target::Item(mi, first.to_string()))
        } else if let Some(&g) = module.globs.iter().find(|&&g| self.find_item(g, first).is_some_and(|it| it.decls.iter().any(|&d| self.ast.decl(d).is_pub))) {
            Some(Target::Item(g, first.to_string()))
        } else {
            None
        };
        match start {
            Some(t) => self.follow(t, rest),
            // A fully qualified path: the longest prefix naming a module.
            None => (1..=path.len())
                .rev()
                .find_map(|n| self.module_index(&path[..n].join(".")).and_then(|m| self.follow(Target::Module(m), &path[n..])))
        }
    }

    /// Walks the rest of a path from a resolved module or item.
    fn follow(&self, target: Target, rest: &[&str]) -> Option<String> {
        let anchor = match (target, rest) {
            (Target::Module(m), []) => module_anchor(&self.modules[m].name),
            (Target::Module(m), [item, tail @ ..]) => return self.follow(Target::Item(m, item.to_string()), tail),
            (Target::Item(m, item), []) => item_anchor(&self.modules[m].name, &item),
            (Target::Item(m, item), [member]) => item_anchor(&self.modules[m].name, &format!("{item}.{member}")),
            _ => return None,
        };
        self.anchors.contains(&anchor).then_some(anchor)
    }

    /// Index of the module with id `id`.
    pub fn module_of(&self, id: ModuleId) -> Option<usize> {
        self.modules.iter().position(|m| m.id == id)
    }

    /// Source text of `span`.
    pub fn text(&self, span: Span) -> &str {
        self.sources.get(span.file_id).text.get(span.range()).unwrap_or("")
    }

    /// 1-based line of `span`'s start.
    pub fn line(&self, span: Span) -> u32 {
        self.sources.get(span.file_id).offset_to_line_col_utf16(span.start).0 + 1
    }

    /// The `@if` condition guarding a declaration, as source text (`None` when unconditional).
    pub fn guard_text(&self, d: DeclId) -> Option<String> {
        let g = self.ast.decl_guard.get(&d)?;
        let terms = &self.ast.cfg_guards[*g as usize].terms;
        let parts: Vec<String> = terms
            .iter()
            .map(|&(e, expected)| {
                let t = collapse_ws(self.text(self.ast.expr(e).span));
                if expected { t } else { format!("!({t})") }
            })
            .collect();
        (!parts.is_empty()).then(|| parts.join(" && "))
    }

    /// Concise `@if` / `@else` label for a declaration within an `@if` chain (`None` when unconditional).
    /// Returns `"else"` for a top-level `@else` branch and just the branch condition for `@else @if(cond)`.
    pub fn short_guard_text(&self, d: DeclId) -> Option<String> {
        let g = self.ast.decl_guard.get(&d)?;
        let terms = &self.ast.cfg_guards[*g as usize].terms;
        if terms.is_empty() {
            return None;
        }
        if terms.iter().all(|&(_, expected)| !expected) {
            return Some("else".to_string());
        }
        if let Some(&(last_e, true)) = terms.last()
            && terms[..terms.len() - 1].iter().all(|&(_, expected)| !expected)
        {
            return Some(collapse_ws(self.text(self.ast.expr(last_e).span)));
        }
        self.guard_text(d)
    }

    /// Whether `decls` covers every target/build configuration (contains an unguarded declaration,
    /// a top-level `@else` branch, or a complementary pair such as `x == y` and `x != y`).
    pub fn guards_exhaustive(&self, decls: &[DeclId]) -> bool {
        let mut single_pos: Vec<String> = Vec::new();
        for &d in decls {
            let Some(&g) = self.ast.decl_guard.get(&d) else {
                return true;
            };
            let terms = &self.ast.cfg_guards[g as usize].terms;
            if terms.is_empty() || terms.iter().all(|&(_, expected)| !expected) {
                return true;
            }
            if terms.len() == 1 && terms[0].1 {
                single_pos.push(collapse_ws(self.text(self.ast.expr(terms[0].0).span)));
            }
        }
        for i in 0..single_pos.len() {
            for j in (i + 1)..single_pos.len() {
                if guards_complementary(&single_pos[i], &single_pos[j]) {
                    return true;
                }
            }
        }
        false
    }

    /// The module guard (`@if(cond);` after the `module` line) as source text.
    pub fn module_guard_text(&self, m: ModuleId) -> Option<String> {
        self.ast.module(m).guard.map(|e| collapse_ws(self.text(self.ast.expr(e).span)))
    }

    /// Span of a declaration's name (or of the whole item when it has none), for source links.
    pub fn decl_span(&self, d: DeclId) -> Span {
        let decl = self.ast.decl(d);
        match &decl.kind {
            DeclKind::Context { span, .. } | DeclKind::StaticAssert { span, .. } => *span,
            _ => decl.name().map(|n| n.span).unwrap_or_default(),
        }
    }
}

/// Collapses runs of whitespace (including newlines) into single spaces.
pub fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether two single-term `@if` conditions are syntactic complements (`a == b` vs `a != b`, or `x` vs `!x`).
fn guards_complementary(a: &str, b: &str) -> bool {
    fn strip_neg(s: &str) -> Option<&str> {
        let rest = s.strip_prefix('!')?.trim();
        Some(rest.strip_prefix('(').and_then(|r| r.strip_suffix(')')).map(str::trim).unwrap_or(rest))
    }
    fn split_cmp(s: &str) -> Option<(&str, bool, &str)> {
        if let Some((l, r)) = s.split_once("==") {
            Some((l.trim(), true, r.trim()))
        } else if let Some((l, r)) = s.split_once("!=") {
            Some((l.trim(), false, r.trim()))
        } else {
            None
        }
    }
    if strip_neg(a) == Some(b) || strip_neg(b) == Some(a) {
        return true;
    }
    if a.contains("&&") || a.contains("||") || b.contains("&&") || b.contains("||") {
        return false;
    }
    let (Some((al, aeq, ar)), Some((bl, beq, br))) = (split_cmp(a), split_cmp(b)) else {
        return false;
    };
    aeq != beq && ((al == bl && ar == br) || (al == br && ar == bl))
}

/// Opens `path` in the user's browser: `$BROWSER` (a `:`-separated list of commands; `%s` is replaced by
/// the path, otherwise it is appended), else `xdg-open` (Linux/BSD), `open` (macOS) or `start` (Windows).
pub fn open_in_browser(path: &Path) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let target = path.to_string_lossy().into_owned();
    let spawn = |cmd: &mut Command| cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok();
    if let Ok(browsers) = std::env::var("BROWSER") {
        for b in browsers.split(':').map(str::trim).filter(|b| !b.is_empty()) {
            let mut parts: Vec<String> = b.split_whitespace().map(str::to_string).collect();
            if parts.iter().any(|p| p.contains("%s")) {
                parts.iter_mut().for_each(|p| *p = p.replace("%s", &target));
            } else {
                parts.push(target.clone());
            }
            if spawn(Command::new(&parts[0]).args(&parts[1..])) {
                return Ok(());
            }
        }
    }
    let ok = if cfg!(target_os = "windows") {
        spawn(Command::new("cmd").args(["/C", "start", "", &target]))
    } else if cfg!(target_os = "macos") {
        spawn(Command::new("open").arg(&target))
    } else {
        spawn(Command::new("xdg-open").arg(&target))
    };
    if ok { Ok(()) } else { Err(format!("could not open a browser; open `{target}` manually (or set $BROWSER)")) }
}
