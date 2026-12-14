//! `vex` command-line entry point: checks, builds and runs Vex programs by emitting C23 and compiling
//! it with the selected C toolchain (zig cc, clang or gcc; see `toolchain.rs`).

use clap::{Args, Parser, Subcommand};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use vex::driver;
use vex::embed::EmbedPaths;
use vex::progress::{self, Progress, ProgressOptions};
use vex::toolchain::{self, CcJob, IncrementalJob, Toolchain};

mod web_cli;

#[derive(Args, Clone, Copy, Default)]
struct FeedbackArgs {
    /// Suppress status and progress output
    #[arg(short = 'q', long, global = true, conflicts_with = "verbose")]
    quiet: bool,
    /// Show detailed build steps and underlying compiler commands
    #[arg(short = 'v', long, global = true)]
    verbose: bool,
    /// Print a per-phase timing breakdown when the command finishes
    #[arg(long, global = true)]
    timings: bool,
}

impl From<FeedbackArgs> for ProgressOptions {
    fn from(f: FeedbackArgs) -> Self {
        ProgressOptions {
            quiet: f.quiet,
            verbose: f.verbose,
            timings: f.timings,
        }
    }
}

#[derive(Parser)]
#[command(name = "vex", version = vex::version::VERSION_LONG, about = "The Vex compiler: compiles .vx programs to C23 and native or cross-compiled binaries via zig cc / clang")]
struct Cli {
    #[command(flatten)]
    feedback: FeedbackArgs,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Type-check and analyze a program without generating code
    Check {
        file: PathBuf,
        #[command(flatten)]
        c: CArgs,
    },
    /// Emit the generated C23 source
    Emit {
        file: PathBuf,
        /// Output C file (stdout when omitted)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Inline `@embed`ded files as byte lists instead of `#embed` paths (self-contained C file)
        #[arg(long)]
        standalone: bool,
        #[command(flatten)]
        c: CArgs,
    },
    /// Compile to a native executable
    Build {
        file: PathBuf,
        /// Output executable or shared library path (defaults to the source file name)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Compile into a shared library (`.so`/`.dylib`/`.dll`) instead of an executable
        #[arg(long)]
        shared: bool,
        #[command(flatten)]
        c: CArgs,
    },
    /// Compile to a temporary executable and run it
    Run {
        file: PathBuf,
        #[command(flatten)]
        c: CArgs,
        /// Arguments passed to the program
        #[arg(last = true)]
        args: Vec<String>,
    },
    /// Write the files custom module kinds generate (e.g. `gpu` shader bundles) without building
    Artifacts {
        file: PathBuf,
        /// Output directory (default: the current directory)
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[command(flatten)]
        c: CArgs,
    },
    /// Compile and run `test "..."` blocks (or, with `--doc`, the ```vex examples in doc comments)
    Test {
        /// Program to test; with `--doc`: a package directory (default: the current vmm project)
        #[arg(required_unless_present_any = ["doc", "std"])]
        file: Option<PathBuf>,
        /// Only run tests whose module or name contains this substring
        #[arg(long)]
        filter: Option<String>,
        /// Run the package's doc tests: every ```vex block in a `///` comment
        #[arg(long)]
        doc: bool,
        /// With `--doc`: test the standard library's doc comments
        #[arg(long, requires = "doc")]
        std: bool,
        #[command(flatten)]
        c: CArgs,
    },
    /// Generate an HTML documentation page from `///` doc comments
    Doc(DocArgs),
    /// Generate the documentation page and open it in the browser (`vex doc --open`)
    Docs(DocArgs),
    /// Start the Vex Language Server Protocol (LSP) server over stdio
    Lsp,
    /// Format Vex source files in place (or verify formatting with `--check`)
    Fmt {
        /// `.vx` files to format
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Check formatting without writing changes (exits non-zero if any file would change)
        #[arg(long)]
        check: bool,
    },
    /// Build, deploy, inspect, and manage Vex web services and `vexd` clusters
    Web(web_cli::WebArgs),
    /// Show or install the C toolchain (zig) used to build generated C
    Toolchain {
        #[command(subcommand)]
        action: Option<ToolchainCmd>,
        /// C compiler to inspect: `zig`, `clang`, `gcc` or a path
        #[arg(long, value_name = "CC")]
        cc: Option<String>,
        /// Target to inspect (preset or triple)
        #[arg(long, value_name = "TARGET")]
        target: Option<String>,
    },
}

/// Arguments of `vex doc` / `vex docs`.
#[derive(Args, Clone)]
#[command(args_conflicts_with_subcommands = true)]
struct DocArgs {
    /// Query documentation from the terminal (`search`, `show`, `list`)
    #[command(subcommand)]
    action: Option<DocCmd>,
    /// Package directory or single `.vx` file (default: the vmm project here, else the standard library)
    path: Option<PathBuf>,
    /// Document the standard library
    #[arg(long, conflicts_with = "path")]
    std: bool,
    /// Also document non-`pub` items and fields
    #[arg(long)]
    private: bool,
    /// Open the page in the browser ($BROWSER, else the system default)
    #[arg(long)]
    open: bool,
    /// Output HTML file (default: `target/doc/<package>.html`; std: `~/.vex/doc/std-<version>.html`)
    #[arg(short, long)]
    output: Option<PathBuf>,
    /// Link to a related page in the sidebar and on the home page: `TITLE=HREF[=SUMMARY]` (repeatable)
    #[arg(long = "link", value_name = "TITLE=HREF[=SUMMARY]")]
    links: Vec<String>,
}

/// Terminal documentation query subcommands (`vex doc[s] search|show|list`).
#[derive(Subcommand, Clone)]
enum DocCmd {
    /// Search modules, items, methods, spec chapters, guides, and tutorial lessons
    Search {
        /// Search terms (e.g. `Map.put`, `read_to_string`, `"hash map"`)
        #[arg(required = true)]
        query: Vec<String>,
        /// Filter to a package or section (e.g. `std`, `gpu`, `web`, `spec`, `guides`, `tutorial`)
        #[arg(long, value_name = "PKG")]
        pkg: Option<String>,
        /// Filter by item kind (`module`, `struct`, `enum`, `variant`, `interface`, `fn`, `method`, `global`, `attribute`, `spec`, `guide`, `tutorial`)
        #[arg(long, value_name = "KIND")]
        kind: Option<String>,
        /// Maximum number of results to show (0 for unlimited)
        #[arg(long, default_value_t = 30)]
        limit: usize,
        /// Include non-`pub` items
        #[arg(long)]
        private: bool,
    },
    /// Show full documentation for a module, item, member, spec chapter, guide, or tutorial
    Show {
        /// Target path (e.g. `std.collections.map`, `std.collections.map.Map.put`, `spec:generics`, `guide:web/routing-and-json`)
        target: String,
        /// Include non-`pub` items and fields
        #[arg(long)]
        private: bool,
    },
    /// List available packages and doc sections, or the modules/chapters within one
    List {
        /// Optional package name or section (`std`, `gpu`, `spec`, `guides`, `tutorial`, ...)
        scope: Option<String>,
        /// Include non-`pub` items
        #[arg(long)]
        private: bool,
    },
}

#[derive(Subcommand)]
enum ToolchainCmd {
    /// Download the pinned zig release into ~/.vex/toolchain
    Install,
    /// List target presets usable with `--target`
    Targets,
}

/// C toolchain flags shared by all subcommands, including --target, --cc, and the `@if` inputs --feature and -D
/// NAME[=VALUE]. CArgs::toolchain selects the toolchain, downloading zig if needed.
#[derive(Args, Clone, Default)]
struct CArgs {
    /// Add a C include directory (used by @c_import and clang)
    #[arg(short = 'I', value_name = "DIR")]
    include: Vec<PathBuf>,
    /// Add a library search directory
    #[arg(short = 'L', value_name = "DIR")]
    lib_dirs: Vec<PathBuf>,
    /// Link a library, e.g. `-l raylib`
    #[arg(short = 'l', value_name = "LIB")]
    libs: Vec<String>,
    /// Optimized build without debug checks (see `--optimize`)
    #[arg(long)]
    release: bool,
    /// What `--release` builds optimize for: `balanced` (default), `speed`, `size` or `build_time`
    #[arg(long, value_name = "MODE")]
    optimize: Option<String>,
    /// Extra flag passed through to the C compiler (repeatable)
    #[arg(long = "cflag", value_name = "FLAG", allow_hyphen_values = true)]
    cflags: Vec<String>,
    /// Target to build for: a preset (`linux`, `linux-static`, `windows`, `macos`, ... see
    /// `vex toolchain targets`) or a zig triple; default native (env: VEX_TARGET)
    #[arg(long, value_name = "TARGET")]
    target: Option<String>,
    /// C compiler: `zig`, `clang`, `gcc` or a path; default zig if available (env: VEX_CC)
    #[arg(long, value_name = "CC")]
    cc: Option<String>,
    /// Enable a feature for `@if(feature("NAME"))` (repeatable)
    #[arg(long = "feature", value_name = "NAME")]
    features: Vec<String>,
    /// Define NAME (value `1`) or NAME=VALUE for `@if(define("NAME"))` (repeatable; not passed to C)
    #[arg(short = 'D', value_name = "NAME[=VALUE]")]
    defines: Vec<String>,
    /// Do not make the standard library (`import std.*`) available
    #[arg(long)]
    no_std: bool,
    /// Enable a compiler-bundled opt-in package, e.g. `--pkg gpu` (repeatable)
    #[arg(long = "pkg", value_name = "NAME")]
    pkgs: Vec<String>,
}

/// Splits `-D NAME[=VALUE]` into `(NAME, VALUE)`; the value defaults to `1`.
fn parse_define(d: &str) -> (String, String) {
    match d.split_once('=') {
        Some((k, v)) => (k.to_string(), v.to_string()),
        None => (d.to_string(), "1".to_string()),
    }
}

impl CArgs {
    fn toolchain(&self) -> Option<Toolchain> {
        match Toolchain::select(self.cc.as_deref(), self.target.as_deref(), true) {
            Ok(tc) => Some(tc),
            Err(e) => {
                eprintln!("error: {e}");
                None
            }
        }
    }
}

fn front_end(file: &Path, c: &CArgs, embed_paths: EmbedPaths, progress: &Progress) -> Option<String> {
    let tc = c.toolchain()?;
    front_end_mode(file, c, &tc, false, embed_paths, progress)?.c_code
}

fn front_end_mode(file: &Path, c: &CArgs, tc: &Toolchain, test_mode: bool, embed_paths: EmbedPaths, progress: &Progress) -> Option<driver::Output> {
    let cfg = compile_config(c, tc, test_mode, embed_paths, progress);
    let out = driver::compile_project(file, &|p| std::fs::read_to_string(p).ok(), &cfg);
    report(&out, file, out.c_code.is_none(), progress);
    out.c_code.is_some().then_some(out)
}

/// Prints diagnostics and, when `failed`, the summary line.
fn report(out: &driver::Output, file: &Path, failed: bool, progress: &Progress) {
    let color = std::io::stderr().is_terminal();
    if !out.diags.list.is_empty() || failed {
        progress.clear();
    }
    if !out.diags.list.is_empty() {
        eprint!("{}", out.render_diagnostics(color));
    }
    if failed {
        let n = out.diags.error_count();
        eprintln!("error: could not compile `{}` due to {n} previous error{}", file.display(), if n == 1 { "" } else { "s" });
    }
}

fn compile_config(c: &CArgs, tc: &Toolchain, test_mode: bool, embed_paths: EmbedPaths, progress: &Progress) -> driver::CompileConfig {
    driver::CompileConfig {
        include_dirs: c.include.clone(),
        cflags: c.cflags.clone(),
        test_mode,
        toolchain: Some(tc.clone()),
        embed_paths,
        release: c.release,
        features: c.features.clone(),
        defines: c.defines.iter().map(|d| parse_define(d)).collect(),
        no_std: c.no_std,
        vex_packages: c.pkgs.clone(),
        progress: progress.clone(),
        header_cache_dir: Some(vex::toolchain::vex_home().join("cache/c_headers")),
        ..Default::default()
    }
}

struct BuildSummary {
    exe: PathBuf,
    cached: bool,
    units: Option<(usize, usize)>,
}

impl BuildSummary {
    fn format_finished(&self, release: bool, progress: &Progress) -> String {
        let profile = if release { "release" } else { "debug" };
        let how = match self.units {
            Some((n, total)) if !self.cached => format!("compiled {n}/{total} units"),
            _ if self.cached => "cached".to_string(),
            _ => "compiled".to_string(),
        };
        format!(
            "`{profile}` profile [{how}] in {} ({})",
            progress::format_duration(progress.elapsed()),
            self.exe.display()
        )
    }
}

/// Selects the toolchain, runs the front end, writes <exe>.c and compiles it with Toolchain::compile
/// (or Toolchain::compile_shared_lib when `shared` is true).
fn build(file: &Path, output: Option<PathBuf>, shared: bool, c: &CArgs, progress: &Progress) -> Option<BuildSummary> {
    if shared {
        return build_shared(file, output, c, progress);
    }
    build_mode(file, output, c, false, false, progress)
}

fn build_shared(file: &Path, output: Option<PathBuf>, c: &CArgs, progress: &Progress) -> Option<BuildSummary> {
    let tc = c.toolchain()?;
    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("lib");
    let lib_path = output.unwrap_or_else(|| PathBuf::from(tc.shared_lib_name(stem)));
    let out = front_end_mode(file, c, &tc, false, EmbedPaths::Absolute, progress)?;
    let code = out.c_code.clone().unwrap();
    let c_file = lib_path.with_extension("c");
    if let Err(e) = std::fs::write(&c_file, code) {
        progress.clear();
        eprintln!("error: could not write `{}`: {e}", c_file.display());
        return None;
    }
    let mut include_dirs = vec![file.parent().unwrap_or(Path::new(".")).to_path_buf()];
    include_dirs.extend(out.package_roots.iter().cloned());
    include_dirs.extend(c.include.iter().cloned());
    let cpp_shim = out.cpp_shim.as_deref().map(|code| vex::toolchain::CppShimJob {
        code,
        std: "c++20",
        include_dirs: &[],
        cxxflags: &[],
    });
    let job = CcJob {
        c_file: &c_file,
        exe: &lib_path,
        release: c.release,
        include_dirs,
        lib_dirs: c.lib_dirs.clone(),
        libs: c.libs.clone(),
        cflags: c.cflags.clone(),
        cpp_shim,
        progress: progress.clone(),
    };
    match tc.compile_shared_lib(&job) {
        Ok(()) => write_kind_files(&out, &lib_path).then_some(BuildSummary { exe: lib_path, cached: false, units: None }),
        Err(e) => {
            progress.clear();
            eprintln!("error: {e}");
            None
        }
    }
}

fn build_mode(file: &Path, output: Option<PathBuf>, c: &CArgs, test_mode: bool, must_run: bool, progress: &Progress) -> Option<BuildSummary> {
    let tc = c.toolchain()?;
    if must_run && !tc.runs_on_host() {
        progress.clear();
        eprintln!("error: cannot run a `{}` binary on this host; use `vex build --target` instead", tc.target_name());
        return None;
    }
    let exe = tc.exe_name(&output.unwrap_or_else(|| PathBuf::from(file.file_stem().unwrap_or_default())));
    let optimize = match c.optimize.as_deref().map(vex::toolchain::Optimize::parse).transpose() {
        Ok(o) => o.unwrap_or_default(),
        Err(e) => {
            progress.clear();
            eprintln!("error: {e}");
            return None;
        }
    };
    // Debug builds and release builds (except `--optimize speed`) are incremental: one C file per module,
    // cached objects. Test builds and `speed` release builds compile one translation unit.
    if !test_mode && (!c.release || !optimize.unity()) {
        return build_incremental(file, &exe, c, &tc, optimize, progress);
    }
    let out = front_end_mode(file, c, &tc, test_mode, EmbedPaths::Absolute, progress)?;
    let code = out.c_code.clone().unwrap();
    let c_file = exe.with_extension("c");
    if let Err(e) = std::fs::write(&c_file, code) {
        progress.clear();
        eprintln!("error: could not write `{}`: {e}", c_file.display());
        return None;
    }
    let mut include_dirs = vec![file.parent().unwrap_or(Path::new(".")).to_path_buf()];
    include_dirs.extend(out.package_roots.iter().cloned());
    include_dirs.extend(c.include.iter().cloned());
    let cpp_shim = out.cpp_shim.as_deref().map(|code| vex::toolchain::CppShimJob {
        code,
        std: "c++20",
        include_dirs: &[],
        cxxflags: &[],
    });
    let mut cflags = if c.release && !test_mode { tc.release_flags(optimize).0 } else { Vec::new() };
    cflags.extend(c.cflags.iter().cloned());
    let job = CcJob {
        c_file: &c_file,
        exe: &exe,
        release: c.release,
        include_dirs,
        lib_dirs: c.lib_dirs.clone(),
        libs: c.libs.clone(),
        cflags,
        cpp_shim,
        progress: progress.clone(),
    };
    match tc.compile(&job) {
        Ok(()) => write_kind_files(&out, &exe).then_some(BuildSummary { exe, cached: false, units: None }),
        Err(e) => {
            progress.clear();
            eprintln!("error: {e}");
            None
        }
    }
}

/// Writes the files of custom module kinds (e.g. `clib` headers) next to `exe`.
fn write_kind_files(out: &driver::Output, exe: &Path) -> bool {
    let dir = exe.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    match driver::write_kind_files(&out.kind_files, dir) {
        Ok(_) => true,
        Err(e) => {
            eprintln!("error: {e}");
            false
        }
    }
}

/// Incremental build (debug, or release with `optimize`): per-module C files and objects cached under
/// `$VEX_HOME/cache/build/<key>/`, where the key identifies the source file, target and profile, so `vex run`
/// (which builds into a temporary directory) reuses them too.
fn build_incremental(file: &Path, exe: &Path, c: &CArgs, tc: &Toolchain, optimize: vex::toolchain::Optimize, progress: &Progress) -> Option<BuildSummary> {
    let cfg = compile_config(c, tc, false, EmbedPaths::Absolute, progress);
    let header = "vx_program.h";
    let (out, split) = driver::compile_project_split(file, &|p| std::fs::read_to_string(p).ok(), &cfg, header);
    report(&out, file, split.is_none(), progress);
    let split = split?;
    let abs = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    // Release builds get their own directory, so switching profiles does not drop the other one's objects.
    let profile = if c.release { "|release" } else { "" };
    let key = vex::vmm::fnv1a_64(format!("{}|{}{profile}", abs.display(), tc.cache_tag()).as_bytes());
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let dir = toolchain::vex_home().join("cache/build").join(format!("{stem}-{key:016x}"));
    let mut include_dirs = vec![abs.parent().unwrap_or(Path::new(".")).to_path_buf()];
    include_dirs.extend(out.package_roots.iter().cloned());
    include_dirs.extend(c.include.iter().cloned());
    let cpp_shim = out.cpp_shim.as_deref().map(|code| vex::toolchain::CppShimJob {
        code,
        std: "c++20",
        include_dirs: &[],
        cxxflags: &[],
    });
    let (opt_cflags, link_flags) = if c.release { tc.release_flags(optimize) } else { Default::default() };
    let job = IncrementalJob {
        dir: &dir,
        header_name: header,
        header: &split.header,
        units: &split.units,
        unit_keys: &[("vx_data".to_string(), embed_key(&out))],
        exe,
        release: c.release,
        include_dirs,
        lib_dirs: c.lib_dirs.clone(),
        libs: c.libs.clone(),
        cflags: [opt_cflags, c.cflags.clone()].concat(),
        link_flags,
        cpp_shim,
        progress: progress.clone(),
    };
    match tc.build_incremental(&job) {
        Ok(stats) => write_kind_files(&out, exe).then(|| BuildSummary {
            exe: exe.to_path_buf(),
            cached: stats.compiled == 0 && !stats.linked,
            units: Some((stats.compiled, stats.units)),
        }),
        Err(e) => {
            progress.clear();
            eprintln!("error: {e}");
            None
        }
    }
}

/// Size and mtime of every embedded file: `#embed` inputs the C code only names.
fn embed_key(out: &driver::Output) -> String {
    out.embedded
        .iter()
        .map(|f| {
            let mtime = f.mtime.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
            format!("{}:{}:{mtime}", f.path.display(), f.len)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn toolchain_cmd(action: Option<ToolchainCmd>, cc: Option<String>, target: Option<String>) -> ExitCode {
    match action {
        Some(ToolchainCmd::Install) => match toolchain::install_zig() {
            Ok(p) => println!("zig {} at {}", toolchain::ZIG_VERSION, p.display()),
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
        },
        Some(ToolchainCmd::Targets) => {
            println!("{:<20} {:<26} description", "preset", "triple");
            for (name, triple, desc) in toolchain::presets() {
                println!("{name:<20} {triple:<26} {desc}");
            }
            println!("\nAny zig target triple (e.g. riscv64-linux-musl, x86_64-linux-gnu.2.17) also works.");
        }
        None => match Toolchain::select(cc.as_deref(), target.as_deref(), false) {
            Ok(tc) => println!("{}", tc.describe()),
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::FAILURE;
            }
        },
    }
    ExitCode::SUCCESS
}

/// What `vex doc` / `vex test --doc` work on.
enum DocTarget {
    Project(Box<vex::vmm::ResolvedProject>),
    File(PathBuf),
}

/// `--std` -> the standard library package; a directory -> the vmm project containing it; a `.vx` file ->
/// that file alone; nothing -> the vmm project around the current directory, else (when `std_fallback`)
/// the standard library.
fn doc_target(path: Option<&Path>, std: bool, std_fallback: bool) -> Result<(DocTarget, bool), String> {
    let std_project = || -> Result<(DocTarget, bool), String> {
        let dir = driver::std_package_dir().ok_or("cannot find the standard library (set $VEX_STD)")?;
        Ok((DocTarget::Project(Box::new(vex::vmm::resolve_project(&dir, false)?)), true))
    };
    if std {
        return std_project();
    }
    match path {
        Some(p) if p.is_file() => Ok((DocTarget::File(p.to_path_buf()), false)),
        Some(p) => Ok((DocTarget::Project(Box::new(vex::vmm::resolve_project(&vex::vmm::find_project_root(p)?, false)?)), false)),
        None => match vex::vmm::find_project_root(Path::new(".")) {
            Ok(root) => Ok((DocTarget::Project(Box::new(vex::vmm::resolve_project(&root, false)?)), false)),
            Err(_) if std_fallback => std_project(),
            Err(e) => Err(e),
        },
    }
}

/// Per-user directory for generated std docs and doc test builds (the installed std may be read-only).
fn std_out_dir(sub: &str) -> PathBuf {
    toolchain::vex_home().join(sub)
}

/// `vex doc` / `vex docs`: runs a terminal query subcommand or writes/opens the HTML documentation page.
fn doc_cmd(args: &DocArgs, open: bool) -> ExitCode {
    if let Some(action) = &args.action {
        let result = (|| -> Result<String, String> {
            let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            match action {
                DocCmd::Search { query, pkg, kind, limit, private } => {
                    let corpus = vex::doc::query::QueryCorpus::load(&cwd, *private)?;
                    let opts = vex::doc::query::SearchOptions {
                        query: query.join(" "),
                        pkg: pkg.clone(),
                        kind: kind.clone(),
                        limit: *limit,
                    };
                    corpus.search(&opts)
                }
                DocCmd::Show { target, private } => {
                    let corpus = vex::doc::query::QueryCorpus::load(&cwd, *private)?;
                    corpus.show(target)
                }
                DocCmd::List { scope, private } => {
                    let corpus = vex::doc::query::QueryCorpus::load(&cwd, *private)?;
                    corpus.list(scope.as_deref())
                }
            }
        })();
        return match result {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let result = (|| -> Result<PathBuf, String> {
        let (target, is_std) = doc_target(args.path.as_deref(), args.std, true)?;
        let links = args.links.iter().map(|l| vex::doc::DocLink::parse(l)).collect::<Result<Vec<_>, _>>()?;
        match target {
            DocTarget::Project(proj) => {
                let out = args.output.clone().or_else(|| is_std.then(|| std_out_dir("doc").join(format!("std-{}.html", vex::version::VERSION))));
                let path = vex::vmm::doc_project(&proj, args.private, out, links)?;
                eprintln!("  Documented `{}` -> {}", proj.manifest.package.name, path.display());
                Ok(path)
            }
            DocTarget::File(file) => {
                let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                let display = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let options = vex::doc::DocOptions { title: stem.clone(), version: None, private: args.private, links };
                let mut set = vex::doc::DocSet::load(&[(file.clone(), display)], &|p| std::fs::read_to_string(p).ok(), options);
                let modules: Vec<String> = set.modules.iter().map(|m| m.name.clone()).collect();
                let dir = file.parent().map(Path::to_path_buf).unwrap_or_default();
                set.summaries = vex::driver::doc_summaries(&dir, &modules, &|p| std::fs::read_to_string(p).ok(), &vex::driver::CompileConfig::default());
                if !set.diags.list.is_empty() {
                    eprint!("{}", set.diags.render(&set.sources, std::io::stderr().is_terminal()));
                }
                if set.modules.is_empty() {
                    return Err(format!("could not document `{}`", file.display()));
                }
                let path = args.output.clone().unwrap_or_else(|| PathBuf::from(format!("{stem}.html")));
                vex::vmm::write_doc_page(&set, &path)?;
                eprintln!("  Documented `{}` -> {}", file.display(), path.display());
                Ok(path)
            }
        }
    })();
    let path = match result {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    if open {
        let abs = std::fs::canonicalize(&path).map(vex::driver::clean_path).unwrap_or(path);
        if let Err(e) = vex::doc::open_in_browser(&abs) {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}

/// Converts a child process exit code to an `ExitCode` without clamping negative Windows NTSTATUS
/// crash codes (e.g. `0xC0000409`) to `0` (`SUCCESS`) or truncating non-zero codes ending in `0x00`.
fn exit_code_from_i32(code: i32) -> ExitCode {
    if code == 0 {
        ExitCode::SUCCESS
    } else if (1..=255).contains(&code) {
        ExitCode::from(code as u8)
    } else {
        ExitCode::FAILURE
    }
}

/// `vex test --doc [dir] [--std]`: builds and runs a package's doc tests.
fn doc_test_cmd(path: Option<&Path>, std: bool, filter: Option<&str>, c: &CArgs, progress: &Progress) -> ExitCode {
    let result = (|| -> Result<i32, String> {
        let (target, is_std) = doc_target(path, std, false)?;
        let DocTarget::Project(mut proj) = target else {
            return Err("`vex test --doc` needs a package directory (a single file has no doc tests of its own; run `vex test` on it)".into());
        };
        let tc = Toolchain::select(c.cc.as_deref(), c.target.as_deref(), true)?;
        if !tc.runs_on_host() {
            return Err(format!("cannot run a `{}` binary on this host", tc.target_name()));
        }
        proj.toolchain = Some(tc);
        proj.progress = progress.clone();
        proj.defines.extend(c.defines.iter().map(|d| parse_define(d)));
        let out_dir = is_std.then(|| std_out_dir("cache/doctest/std"));
        vex::vmm::run_doc_tests(&proj, c.release, filter, out_dir)
    })();
    match result {
        Ok(code) => exit_code_from_i32(code),
        Err(e) => {
            progress.clear();
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn format_run_label(label: &Path, args: &[String]) -> String {
    if args.is_empty() {
        format!("`{}`", label.display())
    } else {
        format!("`{} {}`", label.display(), args.join(" "))
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let progress = match &cli.command {
        Cmd::Lsp => Progress::silent(),
        _ => Progress::cli(cli.feedback.into()),
    };
    match cli.command {
        Cmd::Check { file, c } => {
            if front_end(&file, &c, EmbedPaths::Absolute, &progress).is_none() {
                return ExitCode::FAILURE;
            }
            progress.status(
                "Finished",
                &format!("`check` for `{}` in {}", file.display(), progress::format_duration(progress.elapsed())),
            );
            progress.print_timings();
        }
        Cmd::Emit { file, output, standalone, c } => {
            // `#embed` paths are relative to the written C file (the current directory for stdout).
            let embed_paths = if standalone {
                EmbedPaths::Inline
            } else {
                let dir = output.as_deref().and_then(Path::parent).filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
                EmbedPaths::RelativeTo(dir.to_path_buf())
            };
            let Some(code) = front_end(&file, &c, embed_paths, &progress) else { return ExitCode::FAILURE };
            match output {
                Some(p) => {
                    if let Err(e) = std::fs::write(&p, code) {
                        progress.clear();
                        eprintln!("error: could not write `{}`: {e}", p.display());
                        return ExitCode::FAILURE;
                    }
                    progress.status(
                        "Emitted",
                        &format!("C23 source to {} in {}", p.display(), progress::format_duration(progress.elapsed())),
                    );
                }
                None => {
                    progress.clear();
                    print!("{code}");
                }
            }
            progress.print_timings();
        }
        Cmd::Artifacts { file, output, c } => {
            let Some(tc) = c.toolchain() else { return ExitCode::FAILURE };
            let Some(out) = front_end_mode(&file, &c, &tc, false, EmbedPaths::Absolute, &progress) else {
                return ExitCode::FAILURE;
            };
            let dir = output.unwrap_or_else(|| PathBuf::from("."));
            match driver::write_kind_files(&out.kind_files, &dir) {
                Ok(written) => progress.status(
                    "Finished",
                    &format!(
                        "{} artifact file{} in {} in {}",
                        written.len(),
                        if written.len() == 1 { "" } else { "s" },
                        dir.display(),
                        progress::format_duration(progress.elapsed())
                    ),
                ),
                Err(e) => {
                    progress.clear();
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            }
            progress.print_timings();
        }
        Cmd::Build { file, output, shared, c } => {
            let Some(summary) = build(&file, output, shared, &c, &progress) else {
                return ExitCode::FAILURE;
            };
            progress.status("Finished", &summary.format_finished(c.release, &progress));
            progress.print_timings();
        }
        Cmd::Run { file, c, args } => {
            let dir = std::env::temp_dir().join(format!("vex-run-{}", std::process::id()));
            if let Err(e) = std::fs::create_dir_all(&dir) {
                progress.clear();
                eprintln!("error: could not create `{}`: {e}", dir.display());
                return ExitCode::FAILURE;
            }
            let exe = dir.join(file.file_stem().unwrap_or_default());
            let Some(summary) = build_mode(&file, Some(exe), &c, false, true, &progress) else { return ExitCode::FAILURE };
            progress.status("Finished", &summary.format_finished(c.release, &progress));
            progress.print_timings();
            progress.status("Running", &format_run_label(&file, &args));
            progress.clear();
            let status = Command::new(&summary.exe).args(&args).status();
            let _ = std::fs::remove_dir_all(&dir);
            return match status {
                Ok(s) => exit_code_from_i32(s.code().unwrap_or(1)),
                Err(e) => {
                    eprintln!("error: could not run `{}`: {e}", summary.exe.display());
                    ExitCode::FAILURE
                }
            };
        }
        Cmd::Test { file, filter, doc: true, std, c } => return doc_test_cmd(file.as_deref(), std, filter.as_deref(), &c, &progress),
        Cmd::Test { file, filter, c, .. } => {
            let Some(file) = file else { return ExitCode::FAILURE };
            let dir = std::env::temp_dir().join(format!("vex-test-run-{}", std::process::id()));
            if let Err(e) = std::fs::create_dir_all(&dir) {
                progress.clear();
                eprintln!("error: could not create `{}`: {e}", dir.display());
                return ExitCode::FAILURE;
            }
            let exe = dir.join(file.file_stem().unwrap_or_default());
            let Some(summary) = build_mode(&file, Some(exe), &c, true, true, &progress) else { return ExitCode::FAILURE };
            progress.status("Finished", &summary.format_finished(c.release, &progress));
            progress.print_timings();
            let run_args: Vec<String> = filter.iter().cloned().collect();
            progress.status("Running", &format_run_label(&file, &run_args));
            progress.clear();
            let mut cmd = Command::new(&summary.exe);
            if let Some(f) = filter {
                cmd.arg(f);
            }
            let status = cmd.status();
            let _ = std::fs::remove_dir_all(&dir);
            return match status {
                Ok(s) => exit_code_from_i32(s.code().unwrap_or(1)),
                Err(e) => {
                    eprintln!("error: could not run `{}`: {e}", summary.exe.display());
                    ExitCode::FAILURE
                }
            };
        }
        Cmd::Web(args) => return web_cli::run(&args, &progress),
        Cmd::Toolchain { action, cc, target } => return toolchain_cmd(action, cc, target),
        Cmd::Doc(args) => return doc_cmd(&args, args.open),
        Cmd::Docs(args) => return doc_cmd(&args, true),
        Cmd::Lsp => {
            if let Err(e) = vex::lsp::run_stdio_server() {
                eprintln!("error: lsp server exited with error: {e}");
                return ExitCode::FAILURE;
            }
        }
        Cmd::Fmt { files, check } => {
            let mut unformatted = false;
            for file in files {
                let src = match std::fs::read_to_string(&file) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("error: could not read `{}`: {e}", file.display());
                        return ExitCode::FAILURE;
                    }
                };
                let formatted = vex::fmt::format_source(&src, vex::fmt::FormatOptions::default());
                let normalized = src.replace("\r\n", "\n");
                if formatted != normalized {
                    if check {
                        eprintln!("needs formatting: {}", file.display());
                        unformatted = true;
                    } else if let Err(e) = std::fs::write(&file, formatted) {
                        eprintln!("error: could not write `{}`: {e}", file.display());
                        return ExitCode::FAILURE;
                    }
                }
            }
            if unformatted {
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}
