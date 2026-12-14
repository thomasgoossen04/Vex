//! `vmm` — Vex Module Manager command-line entry point.

use clap::{Args, Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use vex::progress::{self, Progress, ProgressOptions};
use vex::toolchain::Toolchain;
use vex::vmm::{
    BuildArtifact, DependencySpec, ResolvedProject, add_dependency, build_project, check_project,
    clean_caches, clean_project, emit_project, find_project_root, init_project, new_project, resolve_project,
    resolve_project_with_progress, select_features,
};

#[derive(Args, Clone, Copy, Default)]
struct FeedbackArgs {
    /// Suppress status and progress output
    #[arg(short = 'q', long, global = true, conflicts_with = "verbose")]
    quiet: bool,
    /// Show detailed build steps and underlying compiler/git commands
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
#[command(name = "vmm", version = vex::version::VERSION_LONG, about = "Vex Module Manager: package manager and build tool for Vex projects")]
struct Cli {
    #[command(flatten)]
    feedback: FeedbackArgs,
    #[command(subcommand)]
    command: Cmd,
}

/// C toolchain / cross-compilation options shared by the build commands.
#[derive(Args, Clone, Default)]
struct TcArgs {
    /// Target to build for: a preset (`linux`, `linux-static`, `windows`, `macos`, ... see
    /// `vex toolchain targets`) or a zig triple; default native (env: VEX_TARGET)
    #[arg(long, value_name = "TARGET")]
    target: Option<String>,
    /// C compiler: `zig`, `clang`, `gcc` or a path; default zig if available (env: VEX_CC)
    #[arg(long, value_name = "CC")]
    cc: Option<String>,
    /// Features to enable for `@if(feature("..."))` (comma-separated or repeated)
    #[arg(long, value_name = "FEATURES", value_delimiter = ',')]
    features: Vec<String>,
    /// What `--release` builds optimize for: `balanced`, `speed`, `size` or `build_time` (overrides
    /// `[release] optimize` in vmm.toml)
    #[arg(long, value_name = "MODE")]
    optimize: Option<String>,
    /// Do not enable the `default` features from `vmm.toml`
    #[arg(long)]
    no_default_features: bool,
    /// Define NAME (value `1`) or NAME=VALUE for `@if(define("NAME"))` (repeatable; not passed to C)
    #[arg(short = 'D', value_name = "NAME[=VALUE]")]
    defines: Vec<String>,
}

/// Splits `-D NAME[=VALUE]` into `(NAME, VALUE)`; the value defaults to `1`.
fn parse_define(d: &str) -> (String, String) {
    match d.split_once('=') {
        Some((k, v)) => (k.to_string(), v.to_string()),
        None => (d.to_string(), "1".to_string()),
    }
}

#[derive(Subcommand)]
enum Cmd {
    /// Create a new Vex package in a new directory
    New {
        /// Package directory / name
        path: PathBuf,
        /// Create a library template (`src/lib.vx`) instead of a binary (`src/main.vx`)
        #[arg(long)]
        lib: bool,
    },
    /// Initialize a `vmm.toml` package in an existing directory
    Init {
        /// Target directory (defaults to current working directory)
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Create a library template (`src/lib.vx`) instead of a binary (`src/main.vx`)
        #[arg(long)]
        lib: bool,
    },
    /// Resolve dependencies, emit C23, and compile the package
    Build {
        /// Build optimized release binary (see `--optimize`)
        #[arg(long)]
        release: bool,
        /// Build a library package as a shared library (`.so`/`.dylib`/`.dll`)
        #[arg(long)]
        shared: bool,
        #[command(flatten)]
        tc: TcArgs,
    },
    /// Build and execute the package binary
    Run {
        /// Build optimized release binary (see `--optimize`)
        #[arg(long)]
        release: bool,
        #[command(flatten)]
        tc: TcArgs,
        /// Arguments passed to the executable
        #[arg(last = true)]
        args: Vec<String>,
    },
    /// Build and run the package with live hot reload and in-window compile error overlay
    Dev {
        #[command(flatten)]
        tc: TcArgs,
        /// Arguments passed to the executable
        #[arg(last = true)]
        args: Vec<String>,
    },
    /// Compile and run all `test "..."` blocks in the package and `tests/*.vx`
    Test {
        /// Only run tests whose module or name contains this substring
        filter: Option<String>,
        /// Filter flag alias (`--filter <SUBSTR>`)
        #[arg(long = "filter")]
        filter_flag: Option<String>,
        /// Run tests in release mode (-O2)
        #[arg(long)]
        release: bool,
        /// Compile the test runner but do not run it (works for any `--target`)
        #[arg(long)]
        no_run: bool,
        /// Run the doc tests instead: every ```vex block in a `///` comment
        #[arg(long, conflicts_with = "no_run")]
        doc: bool,
        #[command(flatten)]
        tc: TcArgs,
    },
    /// Type-check and analyze the package without compiling the generated C
    Check {
        #[command(flatten)]
        tc: TcArgs,
    },
    /// Emit the generated C23 translation unit to `target/{debug,release}/<name>.c` (or stdout)
    Emit {
        /// Use release profile directory (`target/release/<name>.c`)
        #[arg(long)]
        release: bool,
        /// Print generated C23 to stdout instead of writing a file
        #[arg(long)]
        stdout: bool,
        /// Inline `@embed`ded files as byte lists instead of `#embed` paths (self-contained C file)
        #[arg(long)]
        standalone: bool,
        #[command(flatten)]
        tc: TcArgs,
    },
    /// Add a dependency to `vmm.toml` and update `vmm.lock`
    Add {
        /// Dependency package name
        name: String,
        /// Local filesystem path to the dependency package
        #[arg(long)]
        path: Option<String>,
        /// Git repository URL
        #[arg(long)]
        git: Option<String>,
        /// Git tag to checkout
        #[arg(long)]
        tag: Option<String>,
        /// Git branch to track
        #[arg(long)]
        branch: Option<String>,
        /// Exact Git commit revision
        #[arg(long)]
        rev: Option<String>,
    },
    /// Generate the package's HTML documentation (`target/doc/<name>.html`) from `///` doc comments
    Doc {
        /// Also document non-`pub` items and fields
        #[arg(long)]
        private: bool,
        /// Open the page in the browser ($BROWSER, else the system default)
        #[arg(long)]
        open: bool,
        /// Output HTML file
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Fetch and update Git dependencies in `vmm.lock`
    Update,
    /// Remove `target/` and on-disk build/emitter caches (add `--all` to also clear cached Git dependencies)
    Clean {
        /// Also remove cached Git dependency checkouts (`~/.vmm/cache/git`)
        #[arg(long)]
        all: bool,
    },
    /// Install the `writing-vex` and `building-vex-desktop-apps` skills and project instruction pointers
    AiSetup {
        /// Which agent layout to set up: `all` (default), `agents` (`.agents/skills/`), or `claude` (`.claude/skills/`)
        #[arg(long, default_value = "all", value_name = "AGENT")]
        agent: String,
        /// Install globally into `$HOME` (`~/.agents/skills/`, `~/.claude/skills/`) instead of this project
        #[arg(long)]
        global: bool,
        /// Do not create or update `AGENTS.md` / `CLAUDE.md`
        #[arg(long)]
        no_instructions: bool,
        /// Target directory (defaults to `$HOME` with `--global`, else the project root or current directory)
        #[arg(long, value_name = "DIR")]
        dir: Option<PathBuf>,
    },
    /// Start the Vex Language Server Protocol (LSP) server over stdio
    Lsp,
}

/// Finds and resolves the project in the current directory with the requested toolchain.
fn load_project(tc: &TcArgs, must_run: bool, progress: &Progress) -> Result<ResolvedProject, String> {
    let root = find_project_root(Path::new("."))?;
    let mut proj = resolve_project_with_progress(&root, false, progress)?;
    let toolchain = Toolchain::select(tc.cc.as_deref(), tc.target.as_deref(), true)?;
    if must_run && !toolchain.runs_on_host() {
        return Err(format!("cannot run a `{}` binary on this host; use `vmm build --target` instead", toolchain.target_name()));
    }
    proj.toolchain = Some(toolchain);
    if let Some(o) = &tc.optimize {
        proj.optimize = vex::toolchain::Optimize::parse(o)?;
    }
    for d in &tc.defines {
        let (k, v) = parse_define(d);
        proj.defines.retain(|(existing, _)| existing != &k);
        proj.defines.push((k, v));
    }
    select_features(&mut proj, &tc.features, tc.no_default_features)?;
    Ok(proj)
}

fn format_finished(art: &BuildArtifact, release: bool, progress: &Progress) -> String {
    let profile = if release { "release" } else { "debug" };
    let how = match art.units {
        Some((n, total)) if !art.cached => format!("compiled {n}/{total} units"),
        _ if art.cached => "cached".to_string(),
        _ => "compiled".to_string(),
    };
    format!(
        "`{profile}` profile [{how}] in {} ({})",
        progress::format_duration(progress.elapsed()),
        art.exe_file.display()
    )
}

fn format_run_line(exe: &Path, args: &[String]) -> String {
    if args.is_empty() {
        format!("`{}`", exe.display())
    } else {
        format!("`{} {}`", exe.display(), args.join(" "))
    }
}

fn run() -> Result<ExitCode, String> {
    let cli = Cli::parse();
    let progress = match &cli.command {
        Cmd::Lsp => Progress::silent(),
        _ => Progress::cli(cli.feedback.into()),
    };
    let res = run_cmd(cli.command, &progress);
    if res.is_err() {
        progress.clear();
    }
    res
}

fn run_cmd(command: Cmd, progress: &Progress) -> Result<ExitCode, String> {
    match command {
        Cmd::New { path, lib } => {
            let dir = new_project(&path, lib)?;
            progress.status(
                "Created",
                &format!(
                    "{} `{}` package at {}",
                    if lib { "library" } else { "binary (application)" },
                    dir.file_name().unwrap_or_default().to_string_lossy(),
                    dir.display()
                ),
            );
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Init { path, lib } => {
            let manifest = init_project(&path, lib)?;
            progress.status("Initialized", &format!("Vex package in {}", manifest.display()));
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Build { release, shared, tc } => {
            let mut proj = load_project(&tc, false, progress)?;
            if shared {
                proj.shared = true;
            }
            let art = build_project(&proj, release, false)?;
            progress.status("Finished", &format_finished(&art, release, progress));
            progress.print_timings();
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Run { release, tc, args } => {
            let proj = load_project(&tc, true, progress)?;
            if vex::vmm::is_library(&proj) {
                return Err(format!(
                    "package `{}` is a library (`src/lib.vx`) with no `src/main.vx` binary target; `vmm build` builds `lib{}.a`",
                    proj.manifest.package.name, proj.manifest.package.name
                ));
            }
            let art = build_project(&proj, release, false)?;
            progress.status("Finished", &format_finished(&art, release, progress));
            progress.print_timings();
            let rel_exe = art.exe_file.strip_prefix(&proj.root).unwrap_or(&art.exe_file);
            progress.status("Running", &format_run_line(rel_exe, &args));
            progress.clear();
            let vmm_bin = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("vmm"));
            let status = Command::new(&art.exe_file)
                .current_dir(&proj.root)
                .env("VEX_VMM_BIN", &vmm_bin)
                .env("VEX_PKG_NAME", &proj.manifest.package.name)
                .args(&args)
                .status()
                .map_err(|e| format!("could not run `{}`: {e}", art.exe_file.display()))?;
            Ok(exit_code_from_i32(status.code().unwrap_or(1)))
        }
        Cmd::Dev { tc, args } => {
            let proj = load_project(&tc, true, progress)?;
            if vex::vmm::is_library(&proj) {
                return Err(format!(
                    "package `{}` is a library (`src/lib.vx`) with no `src/main.vx` binary target",
                    proj.manifest.package.name
                ));
            }
            let art = build_project(&proj, false, false)?;
            progress.status("Finished", &format_finished(&art, false, progress));
            let rel_exe = art.exe_file.strip_prefix(&proj.root).unwrap_or(&art.exe_file);
            progress.status("Hot Reload", &format_run_line(rel_exe, &args));
            progress.clear();
            let vmm_bin = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("vmm"));
            let status = Command::new(&art.exe_file)
                .current_dir(&proj.root)
                .env("VEX_HOT_RELOAD", "1")
                .env("VEX_HOT_RELOAD_DIR", &proj.root)
                .env("VEX_HOT_RELOAD_EXE", &art.exe_file)
                .env("VEX_VMM_BIN", &vmm_bin)
                .args(&args)
                .status()
                .map_err(|e| format!("could not run `{}`: {e}", art.exe_file.display()))?;
            Ok(exit_code_from_i32(status.code().unwrap_or(1)))
        }
        Cmd::Test {
            filter,
            filter_flag,
            release,
            no_run,
            doc,
            tc,
        } => {
            let proj = load_project(&tc, !no_run, progress)?;
            if doc {
                let code = vex::vmm::run_doc_tests(&proj, release, filter.or(filter_flag).as_deref(), None)?;
                return Ok(exit_code_from_i32(code));
            }
            let art = build_project(&proj, release, true)?;
            progress.status("Finished", &format_finished(&art, release, progress));
            progress.print_timings();
            if no_run {
                return Ok(ExitCode::SUCCESS);
            }
            let filter = filter.or(filter_flag);
            let rel_exe = art.exe_file.strip_prefix(&proj.root).unwrap_or(&art.exe_file);
            let run_args: Vec<String> = filter.iter().cloned().collect();
            progress.status("Running", &format_run_line(rel_exe, &run_args));
            progress.clear();
            let mut cmd = Command::new(&art.exe_file);
            cmd.current_dir(&proj.root);
            if let Some(f) = filter {
                cmd.arg(f);
            }
            let status = cmd
                .status()
                .map_err(|e| format!("could not run `{}`: {e}", art.exe_file.display()))?;
            Ok(exit_code_from_i32(status.code().unwrap_or(1)))
        }
        Cmd::Check { tc } => {
            let proj = load_project(&tc, false, progress)?;
            check_project(&proj, false)?;
            progress.status(
                "Finished",
                &format!(
                    "`check` for package `{}` in {}",
                    proj.manifest.package.name,
                    progress::format_duration(progress.elapsed())
                ),
            );
            progress.print_timings();
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Emit { release, stdout, standalone, tc } => {
            let proj = load_project(&tc, false, progress)?;
            if let Some(c_file) = emit_project(&proj, release, stdout, standalone)? {
                progress.status(
                    "Emitted",
                    &format!("C23 source to {} in {}", c_file.display(), progress::format_duration(progress.elapsed())),
                );
            }
            progress.print_timings();
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Add {
            name,
            path,
            git,
            tag,
            branch,
            rev,
        } => {
            let root = find_project_root(Path::new("."))?;
            let spec = DependencySpec {
                path,
                git,
                tag,
                branch,
                rev,
            };
            add_dependency(&root, &name, spec)?;
            progress.status("Added", &format!("dependency `{name}` to vmm.toml"));
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Doc { private, open, output } => {
            let root = find_project_root(Path::new("."))?;
            let proj = resolve_project(&root, false)?;
            let path = vex::vmm::doc_project(&proj, private, output, Vec::new())?;
            progress.status("Documented", &format!("`{}` -> {}", proj.manifest.package.name, path.display()));
            if open {
                vex::doc::open_in_browser(&std::fs::canonicalize(&path).unwrap_or(path))?;
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Update => {
            let root = find_project_root(Path::new("."))?;
            let proj = resolve_project_with_progress(&root, true, progress)?;
            progress.status(
                "Updated",
                &format!(
                    "{} dependencies in vmm.lock in {}",
                    proj.lockfile.packages.len(),
                    progress::format_duration(progress.elapsed())
                ),
            );
            progress.print_timings();
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Clean { all } => {
            let mut removed: Vec<String> = Vec::new();
            if let Ok(root) = find_project_root(Path::new(".")) {
                let target = root.join("target");
                if target.exists() {
                    clean_project(&root)?;
                    removed.push(target.display().to_string());
                }
            }
            for dir in clean_caches(all)? {
                removed.push(dir.display().to_string());
            }
            if removed.is_empty() {
                progress.status("Clean", "nothing to remove");
            } else {
                progress.status("Cleaned", &format!("{} cached director{}", removed.len(), if removed.len() == 1 { "y" } else { "ies" }));
                for p in &removed {
                    progress.verbose(&format!("removed {p}"));
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::AiSetup { agent, global, no_instructions, dir } => {
            let target = vex::ai_setup::AiTarget::parse(&agent)?;
            let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            let report = vex::ai_setup::run_ai_setup(
                &cwd,
                &vex::ai_setup::AiSetupOptions { target, global, no_instructions, dir },
            )?;
            progress.status("AI setup", &format!("configured {}", report.base_dir.display()));
            for action in &report.actions {
                let shown = action.path.strip_prefix(&report.base_dir).unwrap_or(&action.path);
                println!("  {:>9}  {}", action.status.label(), shown.display());
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Lsp => {
            vex::lsp::run_stdio_server()?;
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn exit_code_from_i32(code: i32) -> ExitCode {
    if code == 0 {
        ExitCode::SUCCESS
    } else if (1..=255).contains(&code) {
        ExitCode::from(code as u8)
    } else {
        ExitCode::FAILURE
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}
