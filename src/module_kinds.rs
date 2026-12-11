//! Custom module kinds (spec/20-module-kinds.md): resolves the keyword of `clib module x;` to an emitter program (a Vex
//! program built on `std.emit`), builds and caches it as a host binary, and speaks the compiler <-> emitter
//! protocol: `describe` yields a `KindInfo`, `run` takes a module's IR (`module_ir.rs`) and returns
//! diagnostics, extra files and C symbol renames. The std kinds live in `std/emitters/<kind>/main.vx`;
//! projects add their own through `CompileConfig::module_kinds` (`vmm.toml [module_kinds]`).

use crate::ast::{AstPool, DeclId, DeclKind, Ident, ModuleId};
use crate::binder::{Res, Sema};
use crate::diagnostics::{Diagnostic, Diagnostics};
use crate::driver::{self, CompileConfig};
use crate::span::{FileId, SourceMap, Span};
use crate::toolchain::{CcJob, Toolchain};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};

/// Version of the protocol in `std/src/emit.vx` (`PROTOCOL_VERSION`).
pub const PROTOCOL_VERSION: u64 = 4;

/// What the compiler emits for modules of a kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmitMode {
    ReplaceC,
    AlongsideC,
    COnly,
}

/// Language features code in a module of a kind may use (mirrors `std.emit.SubsetPolicy`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubsetPolicy {
    pub allow_pointers: bool,
    pub allow_pointer_casts: bool,
    pub allow_raw_slices: bool,
    pub allow_c_import: bool,
    pub allow_recursion: bool,
    pub allow_arena: bool,
    pub allow_ctx: bool,
    pub allow_ctx_writes: bool,
    pub allow_threads: bool,
    pub allow_tagged_unions: bool,
    pub allow_interfaces: bool,
    pub single_threaded_program: bool,
    pub check_reachable: bool,
    /// With `allow_pointer_casts` off, still allow pointer → integer casts (they only read an address).
    pub allow_pointer_to_int: bool,
    /// With `allow_c_import` off, still allow `@c_import` and C functions and values whose whole type is
    /// plain data (`Sema::is_plain_data`; not variadic).
    pub allow_plain_c: bool,
    /// With `allow_arena` on, `Arena` only as the type of a local variable, used only through that local,
    /// and no `ctx.temp`: arenas whose reset the analyzer cannot see are rejected.
    pub local_arenas_only: bool,
    /// Fully qualified item names (`std.mem.arena_allocator.ArenaAllocator`) or module globs (`std.mem.arena_allocator.*`).
    pub deny: Vec<String>,
}

impl Default for SubsetPolicy {
    fn default() -> Self {
        SubsetPolicy {
            allow_pointers: true,
            allow_pointer_casts: true,
            allow_raw_slices: true,
            allow_c_import: true,
            allow_recursion: true,
            allow_arena: true,
            allow_ctx: true,
            allow_ctx_writes: true,
            allow_threads: true,
            allow_tagged_unions: true,
            allow_interfaces: true,
            single_threaded_program: false,
            check_reachable: false,
            allow_pointer_to_int: false,
            allow_plain_c: false,
            local_arenas_only: false,
            deny: Vec::new(),
        }
    }
}

/// A kind's answer to `describe`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KindInfo {
    pub mode: EmitMode,
    pub policy: SubsetPolicy,
    /// Implicit import for modules of the kind: `std.gc` or `std.clib.*`.
    pub prelude: Option<String>,
    /// Build-wide defines turned on when the kind is used (`@if(define("NAME"))`).
    pub defines: Vec<(String, String)>,
}

/// A built and described module kind.
#[derive(Clone, Debug)]
pub struct Kind {
    pub name: String,
    pub exe: PathBuf,
    pub info: KindInfo,
}

/// One diagnostic reported by an emitter (`EmitCtx.error` / `warn`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmitterDiag {
    pub error: bool,
    pub file: u32,
    pub start: u32,
    pub end: u32,
    pub message: String,
}

/// What an emitter's `run` produced.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EmitterOutput {
    pub diags: Vec<EmitterDiag>,
    /// `(path relative to the output directory, content)`.
    pub files: Vec<(String, String)>,
    /// `(C name in the IR, new C name)`.
    pub links: Vec<(String, String)>,
    /// Extra C snippets spliced into the program's C output (`EmitCtx.add_c`).
    pub c_snippets: Vec<String>,
}

use crate::progress::Progress;

/// Resolves kind keywords for one compilation. Built kinds are memoized per process (keyed by the
/// emitter's entry file and toolchain), and their binaries cached on disk under
/// `$VEX_HOME/cache/emitters/` (keyed by the emitter's generated C and the toolchain).
pub struct KindRegistry {
    /// Keyword -> emitter entry file (`std/emitters/<kind>/main.vx` or a project's `[module_kinds]`).
    sources: HashMap<String, PathBuf>,
    toolchain: Option<Toolchain>,
    resolved: HashMap<String, Result<Kind, String>>,
    progress: Progress,
}

type Memo = Mutex<HashMap<(PathBuf, String), Result<Kind, String>>>;

fn memo() -> &'static Memo {
    static MEMO: OnceLock<Memo> = OnceLock::new();
    MEMO.get_or_init(|| Mutex::new(HashMap::new()))
}

impl KindRegistry {
    /// The kinds visible to a compilation: every `<std>/emitters/<kind>/main.vx`, then `config.module_kinds`
    /// (a project mapping wins over a std kind of the same name). Emitters are built with `config.toolchain`
    /// when it targets the host, else with the auto-detected host toolchain.
    pub fn new(config: &CompileConfig) -> KindRegistry {
        let mut sources = HashMap::new();
        if !config.no_kinds {
            let std_root = config.package_roots.get("std").cloned().or_else(|| driver::std_package_dir().map(|d| d.join("src")));
            if let Some(emitters) = std_root.and_then(|r| r.parent().map(|p| p.join("emitters")))
                && let Ok(entries) = std::fs::read_dir(&emitters)
            {
                for e in entries.flatten() {
                    let main = e.path().join("main.vx");
                    if main.is_file() {
                        sources.insert(e.file_name().to_string_lossy().into_owned(), main);
                    }
                }
            }
            for (name, path) in &config.module_kinds {
                sources.insert(name.clone(), emitter_entry(path));
            }
        }
        let toolchain = match &config.toolchain {
            Some(tc) if tc.is_native() => Some(tc.clone()),
            _ => Toolchain::detect_default(),
        };
        KindRegistry { sources, toolchain, resolved: HashMap::new(), progress: config.progress.clone() }
    }

    /// Whether `name` is a known kind keyword (without building it).
    pub fn is_known(&self, name: &str) -> bool {
        self.sources.contains_key(name)
    }

    /// Known kind keywords, sorted (for diagnostics).
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.sources.keys().cloned().collect();
        v.sort();
        v
    }

    /// Builds (or reuses) and describes the kind `name`. `Err` explains an unknown kind or a failed build.
    pub fn resolve(&mut self, name: &str) -> Result<Kind, String> {
        if let Some(r) = self.resolved.get(name) {
            return r.clone();
        }
        let r = match self.sources.get(name) {
            None => Err(format!("unknown module kind `{name}`")),
            Some(main) => {
                let tag = self.toolchain.as_ref().map(|t| t.cache_tag()).unwrap_or_default();
                let key = (main.clone(), tag);
                let cached = memo().lock().unwrap().get(&key).cloned();
                match cached {
                    Some(k) => k,
                    None => {
                        let k = build_kind(name, main, self.toolchain.as_ref(), &self.progress);
                        memo().lock().unwrap().insert(key, k.clone());
                        k
                    }
                }
            }
        };
        self.resolved.insert(name.to_string(), r.clone());
        r
    }

    /// Builds the emitters of the known kinds among `names` that are neither resolved nor memoized yet, in
    /// parallel, so the following `resolve` calls are memo hits. A cold build is mostly the C compile of the
    /// emitter, so projects using several kinds (e.g. `gpu` and `ui_shader`) pay for one build, not each.
    pub fn prefetch(&mut self, names: &[String]) {
        let tag = self.toolchain.as_ref().map(|t| t.cache_tag()).unwrap_or_default();
        let mut todo: Vec<(String, PathBuf)> = Vec::new();
        {
            let memo = memo().lock().unwrap();
            for name in names {
                let Some(main) = self.sources.get(name) else { continue };
                if self.resolved.contains_key(name) || memo.contains_key(&(main.clone(), tag.clone())) || todo.iter().any(|(_, m)| m == main) {
                    continue;
                }
                todo.push((name.clone(), main.clone()));
            }
        }
        if todo.len() < 2 {
            return;
        }
        let built = driver::parallel_map(&todo, |(name, main)| build_kind(name, main, self.toolchain.as_ref(), &self.progress));
        let mut memo = memo().lock().unwrap();
        for ((_, main), k) in todo.into_iter().zip(built) {
            memo.entry((main, tag.clone())).or_insert(k);
        }
    }
}

/// The entry file of a project emitter: a `.vx` file, or a package directory (`src/main.vx` or `main.vx`).
fn emitter_entry(path: &Path) -> PathBuf {
    if path.extension().is_some_and(|e| e == "vx") {
        return path.to_path_buf();
    }
    let src_main = path.join("src/main.vx");
    if src_main.is_file() { src_main } else { path.join("main.vx") }
}

/// Compiles the emitter program at `main` into a cached host binary and runs `describe`.
fn build_kind(name: &str, main: &Path, tc: Option<&Toolchain>, progress: &Progress) -> Result<Kind, String> {
    let Some(tc) = tc else {
        return Err(format!("module kind `{name}` needs a C toolchain to build its emitter; run `vex toolchain install`"));
    };
    let cfg = CompileConfig {
        toolchain: Some(tc.clone()),
        release: true,
        no_kinds: true,
        header_cache_dir: Some(crate::toolchain::vex_home().join("cache/c_headers")),
        ..Default::default()
    };
    let out = driver::compile_project(main, &|p| std::fs::read_to_string(p).ok(), &cfg);
    let Some(c_code) = &out.c_code else {
        return Err(format!("the emitter of module kind `{name}` ({}) does not compile:\n{}", main.display(), out.render_diagnostics(false)));
    };
    let key = crate::vmm::fnv1a_64(format!("{c_code}\0{}\0{}", tc.cache_tag(), crate::version::VERSION).as_bytes());
    let dir = crate::toolchain::vex_home().join("cache/emitters").join(format!("{name}-{key:016x}"));
    let exe = tc.exe_name(&dir.join("emitter"));
    let describe_file = dir.join("describe.txt");
    if !exe.is_file() {
        let timing_name = format!("module kind `{name}` build");
        let _g = progress.slow_phase("Building", format!("module kind `{name}` emitter"), Some(&timing_name));
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create `{}`: {e}", dir.display()))?;
        // Unique names per build so concurrent compiles (other processes or threads) never clash; the
        // finished binary is renamed into place atomically.
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let unique = format!("{}-{}", std::process::id(), SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let c_file = dir.join(format!("emitter-{unique}.c"));
        std::fs::write(&c_file, c_code).map_err(|e| format!("cannot write `{}`: {e}", c_file.display()))?;
        let mut include_dirs = vec![main.parent().unwrap_or(Path::new(".")).to_path_buf()];
        include_dirs.extend(out.package_roots.iter().cloned());
        let tmp = tc.exe_name(&dir.join(format!("emitter-{unique}")));
        // `-O0` (after the release flags, so it wins): emitters run on small IR in milliseconds, while `-O2`
        // made the cold compile of a large emitter (the ~1 MB of C of `gpu`) ~5x slower (~2.9 s vs ~0.6 s).
        let cflags = vec!["-O0".to_string()];
        let job = CcJob { c_file: &c_file, exe: &tmp, release: true, include_dirs, lib_dirs: Vec::new(), libs: Vec::new(), cflags, cpp_shim: None, progress: Progress::silent() };
        tc.compile(&job).map_err(|e| format!("cannot build the emitter of module kind `{name}`: {e}"))?;
        let _ = std::fs::remove_file(&c_file);
        let _ = std::fs::remove_file(tmp.with_extension("pdb"));
        std::fs::rename(&tmp, &exe).map_err(|e| format!("cannot write `{}`: {e}", exe.display()))?;
    } else {
        progress.verbose(&format!("module kind `{name}` emitter cached ({})", exe.display()));
    }
    let text = match std::fs::read_to_string(&describe_file) {
        Ok(t) => t,
        Err(_) => {
            let o = Command::new(&exe).arg("describe").output().map_err(|e| format!("cannot run `{}`: {e}", exe.display()))?;
            if !o.status.success() {
                return Err(format!("the emitter of module kind `{name}` failed to describe itself: {}", String::from_utf8_lossy(&o.stderr).trim()));
            }
            let t = String::from_utf8_lossy(&o.stdout).into_owned();
            let tmp = dir.join(format!("describe-{}.txt", std::process::id()));
            if std::fs::write(&tmp, &t).is_ok() {
                let _ = std::fs::rename(&tmp, &describe_file);
            }
            t
        }
    };
    let info = parse_describe(&text).map_err(|e| format!("module kind `{name}`: {e}"))?;
    Ok(Kind { name: name.to_string(), exe, info })
}

/// Runs `kind`'s emitter on one module's IR text.
pub fn run_emitter(kind: &Kind, ir: &str) -> Result<EmitterOutput, String> {
    let mut child = Command::new(&kind.exe)
        .arg("run")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run the `{}` emitter: {e}", kind.name))?;
    let mut stdin = child.stdin.take().unwrap();
    let input = ir.to_string();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(input.as_bytes());
    });
    let mut stdout = Vec::new();
    let _ = child.stdout.take().unwrap().read_to_end(&mut stdout);
    let mut stderr = String::new();
    let _ = child.stderr.take().unwrap().read_to_string(&mut stderr);
    let _ = writer.join();
    let status = child.wait().map_err(|e| format!("the `{}` emitter: {e}", kind.name))?;
    if !status.success() {
        return Err(format!("the `{}` emitter failed ({status}): {}", kind.name, stderr.trim()));
    }
    parse_output(&String::from_utf8_lossy(&stdout)).map_err(|e| format!("the `{}` emitter: {e}", kind.name))
}

/// After parsing module `m`: resolves its kind keyword (E0950 unknown, E0951 emitter build failure) and adds
/// the kind's prelude import unless the module already has it. Returns the resolved kind and the inserted
/// prelude import, if any.
pub fn attach_kind(ast: &mut AstPool, m: ModuleId, kinds: &mut KindRegistry, diags: &mut Diagnostics) -> Option<(Kind, Option<DeclId>)> {
    let kw = ast.module(m).kind.clone()?;
    if !kinds.is_known(&kw.name) {
        let names = kinds.names().iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ");
        diags.push(
            Diagnostic::error("E0950", format!("unknown module kind `{}`", kw.name), kw.span, "not a module kind")
                .with_help(if names.is_empty() { "no module kinds are available".to_string() } else { format!("known kinds: {names}; projects add their own under `[module_kinds]` in vmm.toml") }),
        );
        return None;
    }
    let kind = match kinds.resolve(&kw.name) {
        Ok(k) => k,
        Err(e) => {
            diags.push(Diagnostic::error("E0951", format!("cannot load module kind `{}`", kw.name), kw.span, "used here").with_note(e));
            return None;
        }
    };
    let mut inserted = None;
    if let Some(prelude) = &kind.info.prelude {
        let (base, alias_name) = match prelude.split_once(" as ") {
            Some((b, a)) => (b.trim(), Some(a.trim())),
            None => (prelude.as_str(), None),
        };
        let (dotted, glob) = match base.strip_suffix(".*") {
            Some(p) => (p, true),
            None => (base, false),
        };
        let segs: Vec<&str> = dotted.split('.').collect();
        let already = ast.module(m).decls.iter().any(|d| match &ast.decl(*d).kind {
            DeclKind::Import { path, glob: g, alias } => {
                g.is_some() == glob
                    && alias.as_ref().map(|a| a.name.as_str()) == alias_name
                    && path.iter().map(|i| i.name.as_str()).eq(segs.iter().copied())
            }
            _ => false,
        });
        if !already {
            let path = segs.iter().map(|s| Ident { name: s.to_string(), span: kw.span }).collect();
            let alias = alias_name.map(|a| Ident { name: a.to_string(), span: kw.span });
            let decl = crate::ast::Decl { kind: DeclKind::Import { path, glob: glob.then_some(kw.span), alias }, is_pub: false, attrs: Vec::new(), doc: None };
            let id = ast.add_decl(decl);
            ast.modules[m.idx()].decls.insert(0, id);
            inserted = Some(id);
        }
    }
    Some((kind, inserted))
}

/// Options for `module_kinds::apply`.
pub struct ApplyOpts<'a> {
    pub kinds: &'a [(ModuleId, Kind)],
    pub inactive: &'a [Span],
    pub defines: &'a [(String, String)],
    pub run: bool,
    pub progress: &'a Progress,
}

/// The post-analysis module kind pass: for every module of a custom kind, checks its subset policy, marks
/// `ReplaceC` modules (E0954 when C-emitted code uses their functions) and, when `opts.run` is set and the
/// module is clean, runs the emitter on its IR, turning its diagnostics into E0953 / W0004, applying its
/// symbol renames to `sema` and returning its files.
pub fn apply(ast: &AstPool, sema: &mut Sema, sources: &SourceMap, opts: &ApplyOpts<'_>, diags: &mut Diagnostics) -> Vec<(String, String)> {
    let mut files = Vec::new();
    for (m, kind) in opts.kinds {
        let m = *m;
        let module = ast.module(m);
        let kw_span = module.kind.as_ref().map(|k| k.span).unwrap_or_default();
        let file = module.path.first().map(|i| i.span.file_id).unwrap_or_default();
        let before = diags.error_count();
        crate::subset::check(ast, sema, m, &kind.name, &kind.info.policy, opts.inactive, diags);
        if kind.info.mode == EmitMode::ReplaceC {
            sema.replaced_modules.insert(m);
            for (i, e) in ast.exprs.iter().enumerate() {
                if e.span.file_id == file {
                    continue;
                }
                if let Some(Res::Func(f)) = sema.expr_res.get(i)
                    && sema.func(*f).module == Some(m)
                {
                    diags.push(
                        Diagnostic::error("E0954", format!("`{}` has no C code: module `{}` is a `{}` module", sema.func(*f).name, module.dotted(), kind.name), e.span, "used from C-emitted code")
                            .with_label(kw_span, format!("`{}` modules replace C emission", kind.name)),
                    );
                }
            }
        }
        if !opts.run || diags.error_count() > before {
            continue;
        }
        let ir = crate::module_ir::module_ir(ast, sema, sources, m, &kind.name, opts.defines);
        let _g = opts.progress.phase("Running", format!("module kind `{}` on `{}`", kind.name, module.dotted()));
        let out = match run_emitter(kind, &ir) {
            Ok(o) => o,
            Err(e) => {
                diags.push(Diagnostic::error("E0951", format!("module kind `{}` failed on `{}`", kind.name, module.dotted()), kw_span, "module declared here").with_note(e));
                continue;
            }
        };
        for d in out.diags {
            let span = Span { file_id: FileId(d.file), start: d.start, end: d.end };
            let span = if sources.files.get(d.file as usize).is_some() { span } else { kw_span };
            let label = format!("reported by the `{}` module kind", kind.name);
            diags.push(if d.error { Diagnostic::error("E0953", d.message, span, label) } else { Diagnostic::warning("W0004", d.message, span, label) });
        }
        for (from, to) in out.links {
            if !is_c_ident(&to) || !rename_symbol(sema, m, &from, &to) {
                diags.push(Diagnostic::error("E0953", format!("module kind `{}` renamed `{from}` to `{to}`, which is not possible", kind.name), kw_span, "in this module").with_note(
                    "the old name must be the C name of a function, struct, enum or global of this module and the new one a C identifier no other item uses",
                ));
            }
        }
        sema.kind_c_snippets.extend(out.c_snippets);
        files.extend(out.files);
    }
    files
}

fn is_c_ident(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Renames the C symbol `from` of an item of module `m` to `to`; false if there is no such item or `to` is taken.
fn rename_symbol(sema: &mut Sema, m: ModuleId, from: &str, to: &str) -> bool {
    if from == to {
        return sema.funcs.iter().any(|f| f.module == Some(m) && f.c_name == from)
            || sema.structs.values().any(|s| s.module == m && s.c_name == from)
            || sema.enums.values().any(|e| e.module == m && e.c_name == from)
            || sema.globals.iter().any(|g| g.module == m && g.c_name == from);
    }
    let taken = sema.funcs.iter().any(|f| f.c_name == to)
        || sema.structs.values().any(|s| s.c_name == to)
        || sema.enums.values().any(|e| e.c_name == to)
        || sema.globals.iter().any(|g| g.c_name == to);
    if taken {
        return false;
    }
    if let Some(f) = sema.funcs.iter_mut().find(|f| f.module == Some(m) && f.c_name == from) {
        f.c_name = to.to_string();
        return true;
    }
    if let Some(s) = sema.structs.values_mut().find(|s| s.module == m && s.c_name == from) {
        s.c_name = to.to_string();
        return true;
    }
    if let Some(e) = sema.enums.values_mut().find(|e| e.module == m && e.c_name == from) {
        e.c_name = to.to_string();
        return true;
    }
    if let Some(g) = sema.globals.iter_mut().find(|g| g.module == m && g.c_name == from) {
        g.c_name = to.to_string();
        return true;
    }
    false
}

// ----- protocol -----

/// Reads the protocol's tokens: whitespace-separated words and integers, and length-prefixed strings
/// (`<len>:<bytes>`).
pub struct Tokens<'a> {
    s: &'a [u8],
    pos: usize,
}

impl<'a> Tokens<'a> {
    pub fn new(s: &'a str) -> Self {
        Tokens { s: s.as_bytes(), pos: 0 }
    }

    fn skip_space(&mut self) {
        while self.pos < self.s.len() && self.s[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }

    pub fn word(&mut self) -> Result<&'a str, String> {
        self.skip_space();
        let start = self.pos;
        while self.pos < self.s.len() && !self.s[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
        if start == self.pos {
            return Err("unexpected end of protocol data".into());
        }
        std::str::from_utf8(&self.s[start..self.pos]).map_err(|_| "invalid UTF-8 in protocol data".to_string())
    }

    pub fn uint(&mut self) -> Result<u64, String> {
        let w = self.word()?;
        w.parse().map_err(|_| format!("expected a number, found `{w}`"))
    }

    pub fn string(&mut self) -> Result<String, String> {
        self.skip_space();
        let start = self.pos;
        while self.pos < self.s.len() && self.s[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        let len: usize = std::str::from_utf8(&self.s[start..self.pos]).ok().and_then(|n| n.parse().ok()).ok_or("expected a string length")?;
        if self.s.get(self.pos) != Some(&b':') || self.pos + 1 + len > self.s.len() {
            return Err("malformed string in protocol data".into());
        }
        let body = &self.s[self.pos + 1..self.pos + 1 + len];
        self.pos += 1 + len;
        Ok(String::from_utf8_lossy(body).into_owned())
    }
}

/// Appends a protocol string (`<len>:<bytes> `).
pub fn put_str(out: &mut String, s: &str) {
    out.push_str(&s.len().to_string());
    out.push(':');
    out.push_str(s);
    out.push(' ');
}

/// Parses the `describe` answer (`vexkind 1 ... end`).
pub fn parse_describe(text: &str) -> Result<KindInfo, String> {
    let mut t = Tokens::new(text);
    if t.word()? != "vexkind" {
        return Err("emitter did not answer `describe` with a `vexkind` header".into());
    }
    let v = t.uint()?;
    if v != PROTOCOL_VERSION {
        return Err(format!("emitter speaks protocol {v}, this compiler speaks {PROTOCOL_VERSION}"));
    }
    let mut info = KindInfo { mode: EmitMode::COnly, policy: SubsetPolicy::default(), prelude: None, defines: Vec::new() };
    loop {
        match t.word()? {
            "end" => break,
            "mode" => {
                info.mode = match t.word()? {
                    "ReplaceC" => EmitMode::ReplaceC,
                    "AlongsideC" => EmitMode::AlongsideC,
                    "COnly" => EmitMode::COnly,
                    m => return Err(format!("unknown emit mode `{m}`")),
                }
            }
            "policy" => {
                let name = t.word()?;
                let on = t.uint()? != 0;
                let p = &mut info.policy;
                let slot = match name {
                    "allow_pointers" => &mut p.allow_pointers,
                    "allow_pointer_casts" => &mut p.allow_pointer_casts,
                    "allow_raw_slices" => &mut p.allow_raw_slices,
                    "allow_c_import" => &mut p.allow_c_import,
                    "allow_recursion" => &mut p.allow_recursion,
                    "allow_arena" => &mut p.allow_arena,
                    "allow_ctx" => &mut p.allow_ctx,
                    "allow_ctx_writes" => &mut p.allow_ctx_writes,
                    "allow_threads" => &mut p.allow_threads,
                    "allow_tagged_unions" => &mut p.allow_tagged_unions,
                    "allow_interfaces" => &mut p.allow_interfaces,
                    "single_threaded_program" => &mut p.single_threaded_program,
                    "check_reachable" => &mut p.check_reachable,
                    "allow_pointer_to_int" => &mut p.allow_pointer_to_int,
                    "allow_plain_c" => &mut p.allow_plain_c,
                    "local_arenas_only" => &mut p.local_arenas_only,
                    other => return Err(format!("unknown policy flag `{other}`")),
                };
                *slot = on;
            }
            "deny" => info.policy.deny.push(t.string()?),
            "prelude" => info.prelude = Some(t.string()?).filter(|s| !s.is_empty()),
            "define" => {
                let n = t.string()?;
                let v = t.string()?;
                info.defines.push((n, v));
            }
            w => return Err(format!("unexpected `{w}` in the kind description")),
        }
    }
    Ok(info)
}

/// Parses the `run` answer (`vexout 1 ... end`).
pub fn parse_output(text: &str) -> Result<EmitterOutput, String> {
    let mut t = Tokens::new(text);
    if t.word()? != "vexout" {
        return Err("no `vexout` header in the emitter output".into());
    }
    let v = t.uint()?;
    if v != PROTOCOL_VERSION {
        return Err(format!("emitter speaks protocol {v}, this compiler speaks {PROTOCOL_VERSION}"));
    }
    let mut out = EmitterOutput::default();
    loop {
        match t.word()? {
            "end" => break,
            "diag" => {
                let error = match t.word()? {
                    "error" => true,
                    "warning" => false,
                    s => return Err(format!("unknown diagnostic severity `{s}`")),
                };
                let file = t.uint()? as u32;
                let start = t.uint()? as u32;
                let end = t.uint()? as u32;
                let message = t.string()?;
                out.diags.push(EmitterDiag { error, file, start, end, message });
            }
            "file" => {
                let path = t.string()?;
                let content = t.string()?;
                out.files.push((path, content));
            }
            "link" => {
                let from = t.string()?;
                let to = t.string()?;
                out.links.push((from, to));
            }
            "c" => {
                out.c_snippets.push(t.string()?);
            }
            w => return Err(format!("unexpected `{w}` in the emitter output")),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describe_roundtrip() {
        let text = "vexkind 4 \nmode AlongsideC \npolicy allow_pointers 0 \ndeny 25:std.mem.arena_allocator.* \nprelude 10:std.clib.* \ndefine 6:VEX_GC 1:1 \nend\n";
        let info = parse_describe(text).unwrap();
        assert_eq!(info.mode, EmitMode::AlongsideC);
        assert!(!info.policy.allow_pointers);
        assert!(info.policy.allow_c_import);
        assert_eq!(info.policy.deny, vec!["std.mem.arena_allocator.*".to_string()]);
        assert_eq!(info.prelude.as_deref(), Some("std.clib.*"));
        assert_eq!(info.defines, vec![("VEX_GC".to_string(), "1".to_string())]);
    }

    #[test]
    fn output_parses_strings_with_spaces_and_newlines() {
        let text = "vexout 4 \ndiag error 0 3 7 9:bad thing \nfile 5:a b.h 5:x\ny z \nlink 3:a_f 1:f \nc 11:int x = 1;\n \nend\n";
        let out = parse_output(text).unwrap();
        assert_eq!(out.diags, vec![EmitterDiag { error: true, file: 0, start: 3, end: 7, message: "bad thing".into() }]);
        assert_eq!(out.files, vec![("a b.h".to_string(), "x\ny z".to_string())]);
        assert_eq!(out.links, vec![("a_f".to_string(), "f".to_string())]);
        assert_eq!(out.c_snippets, vec!["int x = 1;\n".to_string()]);
        assert!(parse_output("vexout 1 end").is_err());
    }
}
