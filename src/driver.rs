//! Compilation pipeline: loads modules, imports C headers, then runs binder, analyzer and C emitter.

use crate::ast::{AstPool, DeclId, DeclKind, ModuleId};
use crate::cfg::{Cfg, CfgEnv};
use crate::binder::Sema;
use crate::c_emitter::SplitC;
use crate::c_import::{self, CHeader};
use crate::cpp_import::{self, CppHeader};
use crate::cpp_shim;
use crate::diagnostics::{Diagnostic, Diagnostics};
use crate::embed::{self, EmbedFile, EmbedPaths};
use crate::span::{FileId, SourceMap, Span};
use crate::module_kinds::{self, Kind, KindRegistry};
use crate::progress::Progress;
use crate::toolchain::Toolchain;
use crate::{analyzer, binder, c_emitter, lexer, parser};
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Result of a compile: generated C23, diagnostics, sources, embedded files, active package roots (for -I), and the
/// files produced by custom module kinds (written with write_kind_files).
pub struct Output {
    pub c_code: Option<String>,
    /// Generated `extern "C"` C++ shim unit (`vx_cpp_shim.cpp`) when the program uses `@cpp_import`.
    pub cpp_shim: Option<String>,
    pub diags: Diagnostics,
    pub sources: SourceMap,
    /// Every file embedded with `@embed` / `@embed_dir` (build inputs besides the sources).
    pub embedded: Vec<EmbedFile>,
    /// Effective package source roots (including the implicit `std`), for the C compiler's `-I` flags.
    pub package_roots: Vec<PathBuf>,
    /// Files produced by custom module kinds (`clib` headers, ...): `(path relative to the output
    /// directory, content)`. Written next to the build output by `write_kind_files`.
    pub kind_files: Vec<(String, String)>,
}

impl Output {
    pub fn render_diagnostics(&self, color: bool) -> String {
        self.diags.render(&self.sources, color)
    }
}

/// Frontend result kept by the LSP: AST, semantic info, diagnostics, sources, module maps, and the module search roots
/// (entry dir, package name, dependency roots) used for import-path completion.
pub struct LspAnalysis {
    pub ast: AstPool,
    pub sema: Sema,
    /// Escape summaries of the analyzed functions (shown in hover).
    pub summaries: analyzer::Summaries,
    pub diags: Diagnostics,
    pub sources: SourceMap,
    pub module_by_path: HashMap<String, ModuleId>,
    pub module_files: HashMap<ModuleId, (FileId, PathBuf)>,
    pub header_cache_dir: Option<PathBuf>,
    /// Regions excluded by `@if` (a whole file: `start: 0, end: u32::MAX`).
    pub inactive: Vec<Span>,
    /// Where `import` paths resolve (for import-path completion): the entry's directory, the package's own
    /// name (an alias for that directory) and each dependency's source root.
    pub root_dir: PathBuf,
    pub package_name: Option<String>,
    pub package_roots: HashMap<String, PathBuf>,
}

/// Frontend configuration (include dirs, packages, toolchain, features, ...). `no_std` disables the implicit std root;
/// `module_kinds` maps project module kind keywords to emitter packages; `no_kinds` disables custom kinds (used to
/// compile emitters).
#[derive(Clone, Default)]
pub struct CompileConfig {
    pub include_dirs: Vec<PathBuf>,
    pub cflags: Vec<String>,
    /// Extra include directories for `@cpp_import` and C++ shim compilation (`vmm.toml [cpp]`).
    pub cpp_include_dirs: Vec<PathBuf>,
    /// C++ standard version (e.g. `"c++20"`; empty defaults to `"c++20"`).
    pub cpp_std: String,
    /// Extra C++ compiler flags (`vmm.toml [cpp] cxxflags`).
    pub cxxflags: Vec<String>,
    pub test_mode: bool,
    pub package_name: Option<String>,
    pub package_roots: HashMap<String, PathBuf>,
    pub extra_roots: Vec<PathBuf>,
    pub header_cache_dir: Option<PathBuf>,
    /// C toolchain (and target) used to import C headers; auto-detected when `None`.
    pub toolchain: Option<Toolchain>,
    /// How the emitted C refers to embedded files.
    pub embed_paths: EmbedPaths,
    /// Release profile (`build.release` in `@if`).
    pub release: bool,
    /// Enabled features (`feature("x")` in `@if`).
    pub features: Vec<String>,
    /// Declared features (`vmm.toml [features]`); `None` accepts any feature name.
    pub known_features: Option<Vec<String>>,
    /// `-D NAME[=value]` (`define("NAME")` in `@if`).
    pub defines: Vec<(String, String)>,
    /// Do not add the implicit `std` package root (`vmm.toml` `[package] std = false`, `vex --no-std`).
    pub no_std: bool,
    /// Compiler-bundled opt-in packages (`vmm.toml` `[package] vex_packages = ["gpu"]`, `vex --pkg gpu`).
    pub vex_packages: Vec<String>,
    /// Project module kinds (`vmm.toml [module_kinds]`): keyword -> emitter package dir or `.vx` file.
    pub module_kinds: Vec<(String, PathBuf)>,
    /// Disable custom module kinds (used when compiling an emitter program itself).
    pub no_kinds: bool,
    /// CLI progress/timing reporter (default: silent no-op).
    pub progress: Progress,
}

#[cfg(any(windows, test))]
fn strip_windows_verbatim_str(s: &str) -> Option<String> {
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return Some(format!(r"\\{rest}"));
    }
    if let Some(rest) = s.strip_prefix(r"\\?\")
        && rest.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && rest.as_bytes().get(1) == Some(&b':')
    {
        return Some(rest.to_string());
    }
    None
}

/// Strips Windows verbatim path prefixes (`\\?\C:\...`, `\\?\UNC\...`) added by
/// `std::fs::canonicalize`, which external tools such as `zig cc` and `clang` reject in `-I`/`-L`.
pub fn clean_path(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    if let Some(clean) = path.to_str().and_then(strip_windows_verbatim_str) {
        return PathBuf::from(clean);
    }
    path
}

/// The standard library package directory (holding `vmm.toml` and `src/`), searched in order:
/// `$VEX_STD`, `<dir of the running executable>/../share/vex/std` (where `install.sh` puts it), then
/// the `std/` folder of the source tree the compiler was built from (development builds).
pub fn std_package_dir() -> Option<PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let is_std = |d: &Path| d.join("src/lib.vx").is_file();
        if let Some(env) = std::env::var_os("VEX_STD") {
            let d = clean_path(PathBuf::from(env));
            return is_std(&d).then_some(d);
        }
        let installed = std::env::current_exe()
            .ok()
            .and_then(|exe| std::fs::canonicalize(exe).ok())
            .map(clean_path)
            .and_then(|exe| exe.parent()?.parent().map(|p| p.join("share/vex/std")));
        let source_tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("std");
        installed.into_iter().chain([source_tree]).find(|d| is_std(d))
    })
    .clone()
}

/// Directory containing compiler-bundled opt-in packages (`pkgs/<name>/`), searched in order:
/// `$VEX_PKGS`, `<exe>/../share/vex/pkgs`, then `<source tree>/pkgs`.
pub fn pkgs_dir() -> Option<PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        if let Some(env) = std::env::var_os("VEX_PKGS") {
            let d = clean_path(PathBuf::from(env));
            return d.is_dir().then_some(d);
        }
        let installed = std::env::current_exe()
            .ok()
            .and_then(|exe| std::fs::canonicalize(exe).ok())
            .map(clean_path)
            .and_then(|exe| exe.parent()?.parent().map(|p| p.join("share/vex/pkgs")));
        let source_tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("pkgs");
        installed.into_iter().chain([source_tree]).find(|d| d.is_dir())
    })
    .clone()
}

/// Resolves a compiler-bundled opt-in package (`pkgs/<name>/`) if it exists and has `src/lib.vx`.
pub fn bundled_package_dir(name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains('/') || name.contains('\\') || name == "." || name == ".." {
        return None;
    }
    let dir = pkgs_dir()?.join(name);
    dir.join("src/lib.vx").is_file().then_some(dir)
}

/// Writes `Output::kind_files` (custom module kind artifacts) under `dir`, creating subdirectories;
/// returns the written paths. Paths that are absolute or leave `dir` are refused.
pub fn write_kind_files(files: &[(String, String)], dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut written = Vec::new();
    for (rel, content) in files {
        let rel_path = Path::new(rel);
        if rel_path.is_absolute() || rel_path.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
            return Err(format!("module kind output path `{rel}` must be relative and stay inside the output directory"));
        }
        let path = dir.join(rel_path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("cannot create `{}`: {e}", parent.display()))?;
        }
        if std::fs::read_to_string(&path).ok().as_deref() != Some(content.as_str()) {
            std::fs::write(&path, content).map_err(|e| format!("cannot write `{}`: {e}", path.display()))?;
        }
        written.push(path);
    }
    Ok(written)
}

/// `config` plus the implicit `std` package root (unless `no_std`) and any opt-in `vex_packages`
/// (registering their `src/` root and `[module_kinds]`).
fn with_implicit_std(config: &CompileConfig) -> Cow<'_, CompileConfig> {
    let need_std = !config.no_std
        && !config.package_roots.contains_key("std")
        && config.package_name.as_deref() != Some("std")
        && std_package_dir().is_some();
    let need_pkgs = !config.vex_packages.is_empty();
    if !need_std && !need_pkgs {
        return Cow::Borrowed(config);
    }
    let mut cfg = config.clone();
    if need_std && let Some(dir) = std_package_dir() {
        cfg.package_roots.insert("std".to_string(), dir.join("src"));
    }
    let mut queue: Vec<String> = config.vex_packages.clone();
    let mut idx = 0;
    while idx < queue.len() {
        let pkg = queue[idx].clone();
        idx += 1;
        if cfg.package_roots.contains_key(&pkg) || cfg.package_name.as_deref() == Some(pkg.as_str()) {
            continue;
        }
        if let Some(pkg_dir) = bundled_package_dir(&pkg) {
            cfg.package_roots.insert(pkg.clone(), pkg_dir.join("src"));
            let manifest_path = pkg_dir.join("vmm.toml");
            if let Ok(m) = crate::vmm::Manifest::load(&manifest_path) {
                for dep_pkg in &m.package.vex_packages {
                    if !queue.contains(dep_pkg) {
                        queue.push(dep_pkg.clone());
                    }
                }
                for (kname, spec) in &m.module_kinds {
                    if !cfg.module_kinds.iter().any(|(n, _)| n == kname)
                        && let Some(p) = &spec.path
                    {
                        cfg.module_kinds.push((kname.clone(), pkg_dir.join(p)));
                    }
                }
                for d in &m.c.include_dirs {
                    let p = pkg_dir.join(d);
                    if !cfg.include_dirs.contains(&p) {
                        cfg.include_dirs.push(p);
                    }
                }
                for f in &m.c.cflags {
                    if !cfg.cflags.contains(f) {
                        cfg.cflags.push(f.clone());
                    }
                }
            }
        }
    }
    Cow::Owned(cfg)
}

/// Runs the full pipeline from an entry file, loading imported modules through `read`.
pub fn compile(entry: &Path, read: &dyn Fn(&Path) -> Option<String>, include_dirs: &[PathBuf]) -> Output {
    compile_with_mode(entry, read, include_dirs, false)
}

/// Runs the full Vex frontend and C23 emitter in normal or test mode.
pub fn compile_with_mode(entry: &Path, read: &dyn Fn(&Path) -> Option<String>, include_dirs: &[PathBuf], test_mode: bool) -> Output {
    compile_project(
        entry,
        read,
        &CompileConfig {
            include_dirs: include_dirs.to_vec(),
            test_mode,
            ..Default::default()
        },
    )
}

/// Compiles an entry .vx file and all transitive imports (filtered by `@if`) across local and dependency package roots
/// into one C translation unit.
pub fn compile_project(entry: &Path, read: &dyn Fn(&Path) -> Option<String>, config: &CompileConfig) -> Output {
    let name = entry.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (mut out, c) = run_pipeline(entry, read, config, |ast, sema, sources| {
        c_emitter::emit(ast, sema, sources, &name, config.test_mode, config.release, &config.embed_paths)
    });
    out.c_code = c;
    out
}

/// Like [`compile_project`], but emits one C file per module for incremental builds (`c_emitter::emit_split`);
/// `header_name` is the shared header's file name. `Output::c_code` stays `None`; the split C is returned
/// on success.
pub fn compile_project_split(entry: &Path, read: &dyn Fn(&Path) -> Option<String>, config: &CompileConfig, header_name: &str) -> (Output, Option<SplitC>) {
    let name = entry.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    run_pipeline(entry, read, config, |ast, sema, sources| {
        c_emitter::emit_split(ast, sema, sources, &name, config.release, &config.embed_paths, header_name)
    })
}

/// Loads, binds and analyzes the program, then runs `emit` on success.
fn run_pipeline<T>(entry: &Path, read: &dyn Fn(&Path) -> Option<String>, config: &CompileConfig, emit: impl FnOnce(&AstPool, &Sema, &SourceMap) -> T) -> (Output, Option<T>) {
    let config = &*with_implicit_std(config);
    let mut package_roots: Vec<PathBuf> = config.package_roots.values().cloned().collect();
    package_roots.sort();
    let mut sources = SourceMap::default();
    let mut diags = Diagnostics::default();
    let mut ast = AstPool::default();
    let root_dir = entry.parent().map(Path::to_path_buf).unwrap_or_default();
    let toolchain = config.toolchain.clone().or_else(Toolchain::detect_default);
    let fail = |diags, sources| (Output { c_code: None, cpp_shim: None, diags, sources, embedded: Vec::new(), package_roots: Vec::new(), kind_files: Vec::new() }, None);

    let entry_label = entry.file_name().and_then(|n| n.to_str()).unwrap_or("program");
    let mut kinds = KindRegistry::new(config);
    let (loaded, config) = {
        let mut g = config.progress.timed_phase("Loading", format!("modules from `{entry_label}`"), "load & parse");
        let res = load_with_kinds(entry, read, config, toolchain.as_ref(), false, &mut kinds, &mut sources, &mut ast, &mut diags);
        g.set_note(format!("{} module{}", ast.modules.len(), if ast.modules.len() == 1 { "" } else { "s" }));
        res
    };
    let config = &*config;
    let Some(loaded) = loaded.filter(|_| !diags.has_errors()) else { return fail(diags, sources) };

    let has_c = ast.modules.iter().flat_map(|m| m.decls.iter()).any(|id| matches!(ast.decl(*id).kind, DeclKind::CImport { .. }));
    let has_cpp = ast.modules.iter().flat_map(|m| m.decls.iter()).any(|id| matches!(ast.decl(*id).kind, DeclKind::CppImport { .. }));
    let (headers, cpp_headers) = if has_c || has_cpp {
        let mut g = config.progress.timed_phase("Importing", "C/C++ headers", "c/c++ imports");
        let h = import_headers(&ast, &root_dir, config, toolchain.as_ref());
        let ch = import_cpp_headers(&ast, &root_dir, config, toolchain.as_ref());
        let total = h.len() + ch.len();
        g.set_note(format!("{total} header{}", if total == 1 { "" } else { "s" }));
        (h, ch)
    } else {
        (Vec::new(), Vec::new())
    };
    let mut sema = {
        let _g = config.progress.timed_phase("Checking", format!("`{entry_label}`"), "bind & analyze");
        let embeds = embed::resolve_all(&ast, &sources, &embed_roots(&root_dir, config), &loaded.cfg.inactive, &mut diags);
        let sema = binder::bind(
            binder::BindInput { ast: &mut ast, entry: loaded.entry_id, module_by_path: &loaded.module_by_path, headers, cpp_headers, embeds },
            &mut diags,
        );
        embed::check_utf8(&sema.embeds, &mut diags);
        if diags.has_errors() {
            return fail(diags, sources);
        }
        analyzer::analyze(&ast, &sema, &mut diags);
        if diags.has_errors() {
            return fail(diags, sources);
        }
        sema
    };
    let kind_files = if !loaded.kinds.is_empty() {
        let mut names: Vec<&str> = loaded.kinds.iter().map(|(_, k)| k.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        let mut g = config.progress.timed_phase("Emitting", format!("module kinds ({})", names.join(", ")), "module kinds");
        g.set_note(names.join(", "));
        let apply_opts = module_kinds::ApplyOpts { kinds: &loaded.kinds, inactive: &loaded.cfg.inactive, defines: &config.defines, run: true, progress: &config.progress };
        module_kinds::apply(&ast, &mut sema, &sources, &apply_opts, &mut diags)
    } else {
        Vec::new()
    };
    if config.embed_paths == EmbedPaths::Inline {
        embed::load_data(&mut sema.embeds, &mut diags, FileId(0));
    }
    if diags.has_errors() {
        return fail(diags, sources);
    }
    let (cpp_shim, result) = {
        let _g = config.progress.timed_phase("Emitting", format!("C23 for `{entry_label}`"), "emit C");
        let cpp_shim = cpp_shim::emit_shim(&sema);
        let result = emit(&ast, &sema, &sources);
        (cpp_shim, result)
    };
    let embedded = sema.embeds.files.iter().map(|f| EmbedFile { data: None, ..f.clone() }).collect();
    (Output { c_code: None, cpp_shim, diags, sources, embedded, package_roots, kind_files }, Some(result))
}

/// The `@if` configuration for a build: the toolchain's target plus `config`'s profile, features and defines.
pub fn cfg_env(config: &CompileConfig, toolchain: Option<&Toolchain>) -> CfgEnv {
    let mut env = CfgEnv::new(toolchain, config.release, config.test_mode);
    env.features = config.features.iter().cloned().collect();
    env.known_features = config.known_features.as_ref().map(|k| k.iter().cloned().collect());
    env.defines = config.defines.iter().cloned().collect();
    env
}

/// Modules of a program after loading: everything the binder and the LSP need besides the AST.
struct Loaded {
    entry_id: ModuleId,
    module_by_path: HashMap<String, ModuleId>,
    module_files: HashMap<ModuleId, (FileId, PathBuf)>,
    cfg: Cfg,
    /// Modules of a custom kind (spec/20-module-kinds.md), with the resolved kind.
    kinds: Vec<(ModuleId, Kind)>,
}

/// [`load_program`] plus the build defines of the module kinds in use: when a kind turns on a define the
/// config lacks (e.g. `gc` -> `VEX_GC`), the program is loaded again with it, so `@if(define(..))` sees it
/// in every module. Returns the config the program was loaded with.
#[allow(clippy::too_many_arguments)]
fn load_with_kinds<'c>(
    entry: &Path,
    read: &dyn Fn(&Path) -> Option<String>,
    config: &'c CompileConfig,
    toolchain: Option<&Toolchain>,
    lsp: bool,
    kinds: &mut KindRegistry,
    sources: &mut SourceMap,
    ast: &mut AstPool,
    diags: &mut Diagnostics,
) -> (Option<Loaded>, Cow<'c, CompileConfig>) {
    let loaded = load_program(entry, read, config, toolchain, lsp, kinds, sources, ast, diags);
    let mut missing: Vec<(String, String)> = Vec::new();
    for (_, k) in loaded.iter().flat_map(|l| l.kinds.iter()) {
        for (name, value) in &k.info.defines {
            if !config.defines.iter().any(|(n, _)| n == name) && !missing.iter().any(|(n, _)| n == name) {
                missing.push((name.clone(), value.clone()));
            }
        }
    }
    if missing.is_empty() {
        return (loaded, Cow::Borrowed(config));
    }
    let mut cfg = config.clone();
    cfg.defines.extend(missing);
    *sources = SourceMap::default();
    *ast = AstPool::default();
    *diags = Diagnostics::default();
    let loaded = load_program(entry, read, &cfg, toolchain, lsp, kinds, sources, ast, diags);
    (loaded, Cow::Owned(cfg))
}

/// Parses the entry file and every module it (transitively) imports, plus `config.extra_roots`, dropping code
/// excluded by `@if`. Imports of a module whose module guard fails are E0864. `lsp` keeps going on unreadable
/// extra roots and also returns a result when the entry fails to parse partially.
#[allow(clippy::too_many_arguments)]
fn load_program(
    entry: &Path,
    read: &dyn Fn(&Path) -> Option<String>,
    config: &CompileConfig,
    toolchain: Option<&Toolchain>,
    lsp: bool,
    kinds: &mut KindRegistry,
    sources: &mut SourceMap,
    ast: &mut AstPool,
    diags: &mut Diagnostics,
) -> Option<Loaded> {
    let mut kinded: Vec<(ModuleId, Kind)> = Vec::new();
    // Modules with a kind keyword, attached in one batch whenever the import queue drains (so their emitters
    // build in parallel), with whether their imports are scanned (the inserted prelude import then is too).
    let mut pending_kinds: Vec<(ModuleId, bool)> = Vec::new();
    let root_dir = entry.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut cfg = Cfg::new(cfg_env(config, toolchain));
    let Some(text) = read(entry) else {
        let file = sources.add(entry.display().to_string(), "");
        diags.push(Diagnostic::error("E0001", format!("cannot read source file `{}`", entry.display()), Span::new(file, 0, 0), "file not found"));
        return None;
    };
    let (entry_file, entry_id) = parse_file_with_id(entry, text, sources, ast, diags)?;
    let mut module_by_path: HashMap<String, ModuleId> = HashMap::new();
    let mut module_files: HashMap<ModuleId, (FileId, PathBuf)> = HashMap::new();
    // Modules whose module guard failed, by dotted name, with the guard's span.
    let mut guarded_out: HashMap<String, Span> = HashMap::new();
    module_by_path.insert(ast.module(entry_id).dotted(), entry_id);
    module_files.insert(entry_id, (entry_file, entry.to_path_buf()));
    if !cfg.filter_module(ast, entry_id, diags) {
        let g = ast.module(entry_id).guard.map(|g| ast.expr(g).span).unwrap_or_default();
        diags.push(module_unavailable(&ast.module(entry_id).dotted(), g, None));
    }
    let mut queue: Vec<(ModuleId, Option<DeclId>)> = vec![(entry_id, None)];
    if ast.module(entry_id).kind.is_some() {
        pending_kinds.push((entry_id, true));
    }

    for extra_path in &config.extra_roots {
        if lsp && extra_path == entry {
            continue;
        }
        let Some(etext) = read(extra_path) else {
            if !lsp {
                let file = sources.add(extra_path.display().to_string(), "");
                diags.push(Diagnostic::error("E0001", format!("cannot read source file `{}`", extra_path.display()), Span::new(file, 0, 0), "file not found"));
            }
            continue;
        };
        let Some((efid, eid)) = parse_file_with_id(extra_path, etext, sources, ast, diags) else { continue };
        let edotted = ast.module(eid).dotted();
        module_files.insert(eid, (efid, extra_path.clone()));
        let mut scanned = false;
        if let std::collections::hash_map::Entry::Vacant(v) = module_by_path.entry(edotted.clone()) {
            v.insert(eid);
            if cfg.filter_module(ast, eid, diags) {
                queue.push((eid, None));
                scanned = true;
            } else {
                // Root files excluded by their module guard are skipped silently.
                guarded_out.insert(edotted, ast.module(eid).guard.map(|g| ast.expr(g).span).unwrap_or_default());
            }
        }
        if ast.module(eid).kind.is_some() {
            pending_kinds.push((eid, scanned));
        }
    }

    loop {
        // `only`: scan just this decl (a prelude import added after the module's imports were scanned).
        let Some((m, only)) = queue.pop() else {
            if pending_kinds.is_empty() {
                break;
            }
            let batch = std::mem::take(&mut pending_kinds);
            let names: Vec<String> = batch.iter().filter_map(|(m, _)| ast.module(*m).kind.as_ref().map(|k| k.name.clone())).collect();
            kinds.prefetch(&names);
            for (m, scanned) in batch {
                if let Some((k, prelude)) = module_kinds::attach_kind(ast, m, kinds, diags) {
                    kinded.push((m, k));
                    if scanned && let Some(d) = prelude {
                        queue.push((m, Some(d)));
                    }
                }
            }
            continue;
        };
        let imports: Vec<(Vec<String>, bool, Span)> = ast
            .module(m)
            .decls
            .iter()
            .filter(|d| only.is_none_or(|o| o == **d))
            .filter_map(|d| match &ast.decl(*d).kind {
                DeclKind::Import { path, glob, .. } => {
                    let end_span = glob.unwrap_or_else(|| path.last().unwrap().span);
                    Some((path.iter().map(|i| i.name.clone()).collect(), glob.is_some(), path[0].span.to(end_span)))
                }
                _ => None,
            })
            .collect();
        for (segments, is_glob, span) in imports {
            let full_dotted = segments.join(".");
            let parent_dotted = segments[..segments.len() - 1].join(".");
            if let Some(g) = guarded_out.get(&full_dotted).or_else(|| if is_glob { None } else { guarded_out.get(&parent_dotted) }) {
                let name = if guarded_out.contains_key(&full_dotted) { &full_dotted } else { &parent_dotted };
                diags.push(module_unavailable(name, *g, Some(span)));
                continue;
            }
            if module_by_path.contains_key(&full_dotted) {
                continue;
            }
            let (mut file, mut text_opt) = resolve_module_file(&root_dir, config, &segments, read);
            let mut target_segments = segments.clone();
            if text_opt.is_none() && !is_glob && segments.len() >= 2 {
                let parent_segments = &segments[..segments.len() - 1];
                if module_by_path.contains_key(&parent_dotted) {
                    continue;
                }
                let (pfile, ptext_opt) = resolve_module_file(&root_dir, config, parent_segments, read);
                if let Some(ptext) = ptext_opt {
                    file = pfile;
                    target_segments = parent_segments.to_vec();
                    text_opt = Some(ptext);
                }
            }
            let dotted = target_segments.join(".");
            let Some(text) = text_opt else {
                diags.push(
                    Diagnostic::error("E0583", format!("file not found for module `{dotted}`"), span, "imported here")
                        .with_help(format!("create `{}` declaring `module {dotted};`", file.display())),
                );
                continue;
            };
            let Some((fid, id)) = parse_file_with_id(&file, text, sources, ast, diags) else { continue };
            let declared = ast.module(id).dotted();
            if declared != dotted {
                let mspan = ast.module(id).path[0].span.to(ast.module(id).path.last().unwrap().span);
                diags.push(
                    Diagnostic::error("E0584", format!("module name mismatch: expected `{dotted}`, found `{declared}`"), mspan, "declared here")
                        .with_label(span, "imported under this name"),
                );
            }
            module_by_path.insert(dotted.clone(), id);
            module_files.insert(id, (fid, file));
            let scanned = cfg.filter_module(ast, id, diags);
            if scanned {
                queue.push((id, None));
            } else {
                let g = ast.module(id).guard.map(|g| ast.expr(g).span).unwrap_or_default();
                diags.push(module_unavailable(&dotted, g, Some(span)));
                guarded_out.insert(dotted, g);
            }
            if ast.module(id).kind.is_some() {
                pending_kinds.push((id, scanned));
            }
        }
    }
    cfg.filter_stmts(ast, diags);
    Some(Loaded { entry_id, module_by_path, module_files, cfg, kinds: kinded })
}

/// E0864: a module excluded by its module guard is used (imported, or built as the entry).
fn module_unavailable(name: &str, guard: Span, import: Option<Span>) -> Diagnostic {
    match import {
        Some(span) => Diagnostic::error("E0864", format!("module `{name}` is not available for this target"), span, "imported here")
            .with_label(guard, "excluded by this module guard")
            .with_help("guard the import too, e.g. `@if(target.os == \"windows\") import ...;`"),
        None => Diagnostic::error("E0864", format!("module `{name}` is not available for this target"), guard, "this module guard is false"),
    }
}

/// Imports the C header of every active `@c_import` (once per header; later imports of the same header get
/// `Err("already imported")`), in declaration order.
fn import_headers(ast: &AstPool, root_dir: &Path, config: &CompileConfig, toolchain: Option<&Toolchain>) -> Vec<(DeclId, Result<CHeader, String>)> {
    let mut dirs = header_dirs(root_dir, config);
    for d in &config.include_dirs {
        if !dirs.contains(d) {
            dirs.push(d.clone());
        }
    }
    let decls = active_imports(ast, |k| match k {
        DeclKind::CImport { header, .. } => Some(header.as_str()),
        _ => None,
    });
    import_each(decls, config, "C", |header| match toolchain {
        Some(tc) => c_import::import_header_cached(header, &dirs, &config.cflags, config.header_cache_dir.as_deref(), tc),
        None => Err("no C toolchain found for importing C headers; run `vex toolchain install`".to_string()),
    })
}

/// Imports the C++ header of every active `@cpp_import`, in declaration order.
fn import_cpp_headers(ast: &AstPool, root_dir: &Path, config: &CompileConfig, toolchain: Option<&Toolchain>) -> Vec<(DeclId, Result<CppHeader, String>)> {
    let mut dirs = header_dirs(root_dir, config);
    for d in config.include_dirs.iter().chain(config.cpp_include_dirs.iter()) {
        if !dirs.contains(d) {
            dirs.push(d.clone());
        }
    }
    let cpp_std = if config.cpp_std.is_empty() { "c++20" } else { config.cpp_std.as_str() };
    let decls = active_imports(ast, |k| match k {
        DeclKind::CppImport { header, .. } => Some(header.as_str()),
        _ => None,
    });
    import_each(decls, config, "C++", |header| match toolchain {
        Some(tc) => cpp_import::import_header_cached(header, &dirs, &config.cxxflags, cpp_std, config.header_cache_dir.as_deref(), tc),
        None => Err("no C++ toolchain found for importing C++ headers; run `vex toolchain install`".to_string()),
    })
}

/// The entry directory followed by package roots in package-name order.
/// Header lookup and cache keys both depend on the directory order.
fn header_dirs(root_dir: &Path, config: &CompileConfig) -> Vec<PathBuf> {
    let mut dirs = vec![root_dir.to_path_buf()];
    let mut packages: Vec<_> = config.package_roots.iter().collect();
    packages.sort_unstable_by_key(|(name, _)| *name);
    for (_, pkg_root) in packages {
        if !dirs.contains(pkg_root) {
            dirs.push(pkg_root.clone());
        }
    }
    dirs
}

/// Every active declaration `header_of` maps to a header name, in declaration order.
fn active_imports<'a>(ast: &'a AstPool, header_of: impl Fn(&'a DeclKind) -> Option<&'a str>) -> Vec<(DeclId, &'a str)> {
    let mut active: Vec<DeclId> = ast.modules.iter().flat_map(|m| m.decls.iter().copied()).collect();
    active.sort();
    active.into_iter().filter_map(|id| header_of(&ast.decl(id).kind).map(|h| (id, h))).collect()
}

/// Imports each distinct header of `decls` once, in parallel, and pairs every declaration with its result.
/// Only the first declaration of a header gets the import; later ones get `Err("already imported")`, and a
/// failed import gives every declaration of that header the same error.
fn import_each<H: Send>(
    decls: Vec<(DeclId, &str)>,
    config: &CompileConfig,
    lang: &str,
    import: impl Fn(&str) -> Result<H, String> + Sync,
) -> Vec<(DeclId, Result<H, String>)> {
    let mut unique: Vec<&str> = Vec::new();
    for (_, h) in &decls {
        if !unique.contains(h) {
            unique.push(h);
        }
    }
    for h in &unique {
        config.progress.verbose(&format!("import {lang} header `{h}`"));
    }
    config.progress.set_detail(format!("{} {lang} header{}", unique.len(), if unique.len() == 1 { "" } else { "s" }));
    let mut results: HashMap<&str, Result<H, String>> = unique.iter().copied().zip(parallel_map(&unique, |h| import(h))).collect();
    decls
        .into_iter()
        .map(|(id, header)| {
            let result = match results.get(header) {
                Some(Ok(_)) => results.insert(header, Err("already imported".into())).unwrap(),
                Some(Err(e)) => Err(e.clone()),
                None => unreachable!("every header was imported"),
            };
            (id, result)
        })
        .collect()
}

/// Applies `f` to every item on up to `available_parallelism` scoped threads; results keep `items`' order.
/// Runs inline when there is at most one item.
pub fn parallel_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    if items.len() <= 1 {
        return items.iter().map(f).collect();
    }
    let jobs = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(items.len());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<R>>> = items.iter().map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(item) = items.get(i) else { break };
                    *slots[i].lock().unwrap() = Some(f(item));
                }
            });
        }
    });
    slots.into_iter().map(|s| s.into_inner().unwrap().expect("every item was processed")).collect()
}

/// Directories modules are loaded from; embeds may not leave the package root found from these.
fn embed_roots(root_dir: &Path, config: &CompileConfig) -> Vec<PathBuf> {
    let mut roots = vec![root_dir.to_path_buf()];
    roots.extend(config.package_roots.values().cloned());
    roots
}

/// Whether `path`'s directory holds a file named like it in another letter case, and none with its exact name.
fn differs_only_in_case(path: &Path) -> bool {
    let Some(name) = path.file_name() else { return false };
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    // A directory that cannot be listed (or an editor's unsaved file) is left to `read`.
    let Ok(entries) = std::fs::read_dir(dir) else { return false };
    let wanted = name.to_string_lossy();
    let mut other_case = false;
    for entry in entries.flatten() {
        let found = entry.file_name();
        if found == name {
            return false;
        }
        other_case |= found.to_string_lossy().eq_ignore_ascii_case(&wanted);
    }
    other_case
}

fn resolve_module_file(
    root_dir: &Path,
    config: &CompileConfig,
    segments: &[String],
    read: &dyn Fn(&Path) -> Option<String>,
) -> (PathBuf, Option<String>) {
    // On a case-insensitive filesystem `Address.vx` opens `address.vx`, which would turn the item import
    // `mail.Address` into a module: only a file of exactly that name is one.
    let read = |path: &Path| if differs_only_in_case(path) { None } else { read(path) };
    let read: &dyn Fn(&Path) -> Option<String> = &read;
    if let Some(first) = segments.first() {
        if let Some(pkg_root) = config.package_roots.get(first) {
            let mut candidates = Vec::new();
            if segments.len() == 1 {
                candidates.push(pkg_root.join("lib.vx"));
                candidates.push(pkg_root.join(format!("{first}.vx")));
            } else {
                let mut f1 = pkg_root.clone();
                for s in &segments[1..] {
                    f1.push(s);
                }
                f1.set_extension("vx");
                candidates.push(f1);

                let mut f2 = pkg_root.clone();
                for s in segments {
                    f2.push(s);
                }
                f2.set_extension("vx");
                candidates.push(f2);
            }
            for cand in &candidates {
                if let Some(t) = read(cand) {
                    return (cand.clone(), Some(t));
                }
            }
            return (candidates.into_iter().next().unwrap(), None);
        }
        if config.package_name.as_deref() == Some(first.as_str()) {
            let mut candidates = Vec::new();
            if segments.len() == 1 {
                candidates.push(root_dir.join("lib.vx"));
                candidates.push(root_dir.join("main.vx"));
            } else {
                let mut f1 = root_dir.to_path_buf();
                for s in &segments[1..] {
                    f1.push(s);
                }
                f1.set_extension("vx");
                candidates.push(f1);
            }
            for cand in &candidates {
                if let Some(t) = read(cand) {
                    return (cand.clone(), Some(t));
                }
            }
        }
    }

    let mut file = root_dir.to_path_buf();
    for s in segments {
        file.push(s);
    }
    file.set_extension("vx");
    let text = read(&file);
    (file, text)
}

fn parse_file_with_id(path: &Path, text: String, sources: &mut SourceMap, ast: &mut AstPool, diags: &mut Diagnostics) -> Option<(FileId, ModuleId)> {
    let file = sources.add(path.display().to_string(), text);
    let tokens = lexer::lex(file, &sources.get(file).text, diags);
    parser::parse_module(tokens, ast, diags).map(|m| (file, m))
}

/// Runs the resilient frontend (lexer, fault-tolerant parser, cached @c_import, binder, and analyzer) without stopping
/// on parse errors.
pub fn analyze_for_lsp(entry: &Path, read: &dyn Fn(&Path) -> Option<String>, config: &CompileConfig) -> LspAnalysis {
    let config = &*with_implicit_std(config);
    let mut sources = SourceMap::default();
    let mut diags = Diagnostics::default();
    let mut ast = AstPool::default();
    let root_dir = entry.parent().map(Path::to_path_buf).unwrap_or_default();
    let toolchain = config.toolchain.clone().or_else(Toolchain::detect_default);

    let mut kinds = KindRegistry::new(config);
    let (loaded, config) = load_with_kinds(entry, read, config, toolchain.as_ref(), true, &mut kinds, &mut sources, &mut ast, &mut diags);
    let config = &*config;
    let Some(loaded) = loaded else {
        return LspAnalysis {
            ast,
            sema: Sema::default(),
            summaries: Default::default(),
            diags,
            sources,
            module_by_path: HashMap::new(),
            module_files: HashMap::new(),
            header_cache_dir: config.header_cache_dir.clone(),
            inactive: Vec::new(),
            root_dir,
            package_name: config.package_name.clone(),
            package_roots: config.package_roots.clone(),
        };
    };

    let headers = import_headers(&ast, &root_dir, config, toolchain.as_ref());
    let cpp_headers = import_cpp_headers(&ast, &root_dir, config, toolchain.as_ref());
    // Even if there were parse errors, run binder & analyzer so IDE features (completions, hover, defs) remain active!
    let embeds = embed::resolve_all(&ast, &sources, &embed_roots(&root_dir, config), &loaded.cfg.inactive, &mut diags);
    let mut sema = binder::bind(
        binder::BindInput { ast: &mut ast, entry: loaded.entry_id, module_by_path: &loaded.module_by_path, headers, cpp_headers, embeds },
        &mut diags,
    );
    embed::check_utf8(&sema.embeds, &mut diags);
    let summaries = analyzer::analyze(&ast, &sema, &mut diags);
    let apply_opts = module_kinds::ApplyOpts { kinds: &loaded.kinds, inactive: &loaded.cfg.inactive, defines: &config.defines, run: false, progress: &config.progress };
    module_kinds::apply(&ast, &mut sema, &sources, &apply_opts, &mut diags);
    LspAnalysis {
        ast,
        sema,
        summaries,
        diags,
        sources,
        module_by_path: loaded.module_by_path,
        module_files: loaded.module_files,
        header_cache_dir: config.header_cache_dir.clone(),
        inactive: loaded.cfg.inactive,
        root_dir,
        package_name: config.package_name.clone(),
        package_roots: config.package_roots.clone(),
    }
}

/// Escape-summary lines ([`analyzer::describe_summary`]) of the functions of `modules`, keyed
/// `module:Item` or `module:Type.method` (the doc page's item paths), for `vex doc`. Runs the frontend on
/// a virtual entry in `dir` that imports every module; modules that do not build here are skipped.
pub fn doc_summaries(dir: &Path, modules: &[String], read: &dyn Fn(&Path) -> Option<String>, config: &CompileConfig) -> HashMap<String, Vec<String>> {
    let entry = dir.join("__doc_summaries__.vx");
    let mut text = String::from("module __doc_summaries__;\n");
    for m in modules {
        text.push_str(&format!("pub import {m};\n"));
    }
    let entry_path = entry.clone();
    let overlay = move |p: &Path| if p == entry_path.as_path() { Some(text.clone()) } else { read(p) };
    let a = analyze_for_lsp(&entry, &overlay, config);
    let mut out = HashMap::new();
    for (i, f) in a.sema.funcs.iter().enumerate() {
        let (Some(m), Some(_), None) = (f.module, f.decl, &f.inst) else { continue };
        let lines = analyzer::describe_summary(&a.sema, &a.summaries, binder::FuncId(i as u32));
        if lines.is_empty() {
            continue;
        }
        let owner = if f.self_kind.is_some() {
            f.params.first().map(|p| a.sema.types.pointee(p.ty).map(|(t, _, _)| t).unwrap_or(p.ty)).and_then(|t| match a.sema.types.get(t) {
                crate::types::Type::Struct(d) => a.sema.structs.get(d).map(|s| s.name.clone()),
                crate::types::Type::Enum(d) => a.sema.enums.get(d).map(|e| e.name.clone()),
                _ => None,
            })
        } else {
            f.owner.and_then(|d| a.sema.structs.get(&d).map(|s| s.name.clone()).or_else(|| a.sema.enums.get(&d).map(|e| e.name.clone())))
        };
        let name = f.name.split('<').next().unwrap_or_default();
        let path = match owner {
            Some(o) => format!("{}.{name}", o.split('<').next().unwrap_or_default()),
            None => name.to_string(),
        };
        out.insert(format!("{}:{path}", a.ast.module(m).dotted()), lines);
    }
    out
}

/// Test helper compiling a single in-memory file.
#[cfg(test)]
pub fn compile_str(name: &str, text: &str) -> Output {
    let owned = text.to_string();
    let entry = PathBuf::from(name);
    let read = move |p: &Path| if p == entry.as_path() { Some(owned.clone()) } else { None };
    compile(Path::new(name), &read, &[])
}

#[cfg(test)]
pub fn compile_test_str(name: &str, text: &str) -> Output {
    let owned = text.to_string();
    let entry = PathBuf::from(name);
    let read = move |p: &Path| if p == entry.as_path() { Some(owned.clone()) } else { None };
    compile_with_mode(Path::new(name), &read, &[], true)
}

#[cfg(test)]
mod verbatim_path_tests {
    use super::strip_windows_verbatim_str;

    #[test]
    fn strips_drive_and_unc_verbatim_prefixes() {
        assert_eq!(
            strip_windows_verbatim_str(r"\\?\C:\Users\alice\.vex\toolchains\0.1.67\share\vex\std").as_deref(),
            Some(r"C:\Users\alice\.vex\toolchains\0.1.67\share\vex\std")
        );
        assert_eq!(strip_windows_verbatim_str(r"\\?\UNC\server\share\vex").as_deref(), Some(r"\\server\share\vex"));
        assert_eq!(strip_windows_verbatim_str(r"\\?\Volume{01234567}\foo"), None);
        assert_eq!(strip_windows_verbatim_str(r"C:\Users\alice\vex"), None);
        assert_eq!(strip_windows_verbatim_str("/usr/local/share/vex/std"), None);
    }
}

#[cfg(test)]
mod module_case_tests {
    use super::*;

    #[test]
    fn an_item_import_is_not_a_module_on_a_case_insensitive_filesystem() {
        let dir = std::env::temp_dir().join(format!("vex-module-case-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("address.vx"), "module mail.address;\n").unwrap();
        assert!(differs_only_in_case(&dir.join("Address.vx")));
        assert!(!differs_only_in_case(&dir.join("address.vx")));
        assert!(!differs_only_in_case(&dir.join("other.vx")));

        // A reader that ignores case, as macOS does.
        let lower = dir.join("address.vx");
        let read = |p: &Path| {
            let same = p.to_string_lossy().eq_ignore_ascii_case(&lower.to_string_lossy());
            if same { std::fs::read_to_string(&lower).ok() } else { None }
        };
        let mut config = CompileConfig::default();
        config.package_roots.insert("mail".to_string(), dir.clone());
        let item = ["mail".to_string(), "Address".to_string()];
        let module = ["mail".to_string(), "address".to_string()];
        assert!(resolve_module_file(&dir, &config, &item, &read).1.is_none());
        assert!(resolve_module_file(&dir, &config, &module, &read).1.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
