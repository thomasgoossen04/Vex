//! C toolchain selection: finds (or downloads) the C compiler used to build generated C and import
//! C headers, resolves cross-compilation targets, and builds the compiler command lines.
//!
//! `zig cc` is preferred: it is clang + lld with bundled libc for every target, so it needs nothing
//! from the system and cross-compiles out of the box. System `clang` / `gcc` are fallbacks for
//! native builds (with gcc, C headers are parsed by clang or zig: gcc has no AST dump).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};

/// Zig release that `vex toolchain install` downloads.
pub const ZIG_VERSION: &str = "0.17.1";

/// Pinned Zig release tarballs: (host `arch-os`, sha256).
const ZIG_RELEASES: &[(&str, &str)] = &[
    ("x86_64-linux", "3581863e3cbcfd0fce0efc682ce7e9e93da96668a977791d356a26d2a7e9b17a"),
    ("aarch64-linux", "a1546d5646eb184437918d6635ca6b762a0e889eac09cef720ee7a1ed3fe7795"),
    ("x86_64-macos", "9af07b20319fbd0c92ee46ad23e81d6a782b1aaea2cfb8dcbff35f1d2c7ddbb7"),
    ("aarch64-macos", "75f1bc7a1e9852f17ec9a0c1895f767c4ec56d46bc8a834920eece1d0359dd8d"),
    ("x86_64-windows", "b03f477a1943673e02aca0f570e8030dffd536ce1f45cbc4d3326ec31159562e"),
    ("aarch64-windows", "4789895bdb1e312a2ea73b2a7c0a0cc8d2ab62ba6976e834a7c54cf443377c15"),
];

/// Target presets. The non-static `linux*` presets link against glibc 2.28, so binaries
/// run on practically every distribution while still loading system libraries such as GPU drivers.
/// Entries: (name, arch or `None` for the host arch, rest of the triple, description).
const PRESETS: &[(&str, Option<&str>, &str, &str)] = &[
    ("linux", None, "linux-gnu.2.28", "host arch, dynamic glibc >= 2.28 (runs on nearly every distro)"),
    ("linux-static", None, "linux-musl", "host arch, fully static musl binary (no runtime dependencies)"),
    ("linux-x64", Some("x86_64"), "linux-gnu.2.28", "x86_64, dynamic glibc >= 2.28"),
    ("linux-x64-static", Some("x86_64"), "linux-musl", "x86_64, static musl"),
    ("linux-arm64", Some("aarch64"), "linux-gnu.2.28", "aarch64, dynamic glibc >= 2.28"),
    ("linux-arm64-static", Some("aarch64"), "linux-musl", "aarch64, static musl"),
    ("windows", Some("x86_64"), "windows-gnu", "x86_64 Windows (.exe, MinGW ABI)"),
    ("windows-arm64", Some("aarch64"), "windows-gnu", "aarch64 Windows (.exe, MinGW ABI)"),
    ("macos", Some("aarch64"), "macos", "Apple Silicon macOS (system libraries need an SDK)"),
    ("macos-x64", Some("x86_64"), "macos", "Intel macOS (system libraries need an SDK)"),
    ("wasm", Some("wasm32"), "wasi-musl", "WebAssembly (WASI reactor, .wasm)"),
];

/// What a release build optimizes for (`[release] optimize` in `vmm.toml`, `--optimize`). Every mode but
/// `Speed` compiles one C file per module in parallel (cached per unit like debug builds).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Optimize {
    /// `-O2` units plus ThinLTO when the toolchain supports it: close to `Speed` at a fraction of the build time.
    #[default]
    Balanced,
    /// One translation unit at `-O3`: the most cross-module optimization, the slowest build.
    Speed,
    /// `-Os` units plus ThinLTO, unused functions and data dropped by the linker.
    Size,
    /// `-O1` units, no LTO: the fastest optimized build (a relink after an edit only recompiles changed units).
    BuildTime,
}

impl Optimize {
    /// Every mode with its `vmm.toml` / CLI spelling.
    pub const ALL: [(Optimize, &'static str); 4] = [(Optimize::Balanced, "balanced"), (Optimize::Speed, "speed"), (Optimize::Size, "size"), (Optimize::BuildTime, "build_time")];

    pub fn as_str(self) -> &'static str {
        Self::ALL.iter().find(|(o, _)| *o == self).map(|(_, n)| *n).unwrap()
    }

    pub fn parse(s: &str) -> Result<Optimize, String> {
        Self::ALL.iter().find(|(_, n)| *n == s).map(|(o, _)| *o).ok_or_else(|| {
            let names = Self::ALL.iter().map(|(_, n)| format!("`{n}`")).collect::<Vec<_>>().join(", ");
            format!("unknown optimize mode `{s}` (expected one of {names})")
        })
    }

    /// Whether release builds compile the whole program as one translation unit.
    pub fn unity(self) -> bool {
        self == Optimize::Speed
    }
}

/// Kind of C compiler driving builds and header import.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CcKind {
    Zig,
    Clang,
    Gcc,
}

/// A selected C compiler plus the target it builds for (`None` = the host).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toolchain {
    pub kind: CcKind,
    pub program: PathBuf,
    /// Zig-style target triple (`arch-os[-abi[.version]]`), `None` for native builds.
    pub target: Option<String>,
}

/// Inputs for compiling a generated `extern "C"` C++ shim unit alongside Vex's C23 code.
#[derive(Clone, Debug)]
pub struct CppShimJob<'a> {
    pub code: &'a str,
    pub std: &'a str,
    pub include_dirs: &'a [PathBuf],
    pub cxxflags: &'a [String],
}

use crate::progress::Progress;

/// Inputs for compiling one generated C file into an executable.
#[derive(Clone, Debug)]
pub struct CcJob<'a> {
    pub c_file: &'a Path,
    pub exe: &'a Path,
    pub release: bool,
    pub include_dirs: Vec<PathBuf>,
    pub lib_dirs: Vec<PathBuf>,
    pub libs: Vec<String>,
    pub cflags: Vec<String>,
    pub cpp_shim: Option<CppShimJob<'a>>,
    pub progress: Progress,
}

/// Inputs for an incremental build of split C (`c_emitter::emit_split`): one shared header plus units.
#[derive(Clone, Debug)]
pub struct IncrementalJob<'a> {
    /// Build directory: holds the C files, `obj/` and the link stamp.
    pub dir: &'a Path,
    pub header_name: &'a str,
    pub header: &'a str,
    /// `(unit name, C code)`; written to `<dir>/<name>.c`.
    pub units: &'a [(String, String)],
    /// Extra cache key per unit name (e.g. fingerprints of `#embed`ed files the C only names).
    pub unit_keys: &'a [(String, String)],
    pub exe: &'a Path,
    pub release: bool,
    pub include_dirs: Vec<PathBuf>,
    pub lib_dirs: Vec<PathBuf>,
    pub libs: Vec<String>,
    pub cflags: Vec<String>,
    /// Extra flags of the link step (e.g. LTO and the optimization level it codegens at, `--gc-sections`).
    pub link_flags: Vec<String>,
    pub cpp_shim: Option<CppShimJob<'a>>,
    pub progress: Progress,
}

/// What an incremental build did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IncrementalStats {
    /// Units recompiled (the others reused a cached object).
    pub compiled: usize,
    pub units: usize,
    pub linked: bool,
}

/// One entry in a JSON compilation database (`compile_commands.json`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CompileCommand {
    pub directory: String,
    pub file: String,
    pub arguments: Vec<String>,
}

/// Resolves a `--target` value: a preset name (see `presets`), `native`, or a raw Zig triple.
/// Returns `None` for the host.
pub fn resolve_target(name: &str) -> Result<Option<String>, String> {
    let name = name.trim();
    if name.is_empty() || name == "native" || name == "host" {
        return Ok(None);
    }
    if let Some((_, arch, rest, _)) = PRESETS.iter().find(|p| p.0 == name) {
        let arch = arch.unwrap_or(std::env::consts::ARCH);
        return Ok(Some(format!("{arch}-{rest}")));
    }
    if name.split('-').count() >= 2 && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) {
        return Ok(Some(name.to_string()));
    }
    let names: Vec<&str> = PRESETS.iter().map(|p| p.0).collect();
    Err(format!("unknown target `{name}`; use one of {} or a triple like `x86_64-linux-musl`", names.join(", ")))
}

/// Target presets as (name, resolved triple, description), for `vex toolchain targets`.
pub fn presets() -> Vec<(&'static str, String, &'static str)> {
    PRESETS
        .iter()
        .map(|(name, arch, rest, desc)| (*name, format!("{}-{rest}", arch.unwrap_or(std::env::consts::ARCH)), *desc))
        .collect()
}

/// `(arch, os, abi)` of a Zig triple, or of the host for `None` (e.g. `("x86_64", "linux", "gnu")`).
/// A missing ABI (`aarch64-macos`) is `none`; a glibc version suffix (`gnu.2.28`) is dropped.
pub fn target_parts(target: Option<&str>) -> (String, String, String) {
    match target {
        Some(t) => {
            let mut it = t.split('-');
            let arch = it.next().unwrap_or("").to_string();
            let os = it.next().unwrap_or("").split('.').next().unwrap_or("").to_string();
            let abi = it.next().map(|a| a.split('.').next().unwrap_or("").to_string()).filter(|a| !a.is_empty()).unwrap_or_else(|| "none".into());
            (arch, os, abi)
        }
        None => {
            let abi = if cfg!(target_env = "musl") {
                "musl"
            } else if cfg!(target_env = "gnu") {
                "gnu"
            } else if cfg!(target_env = "msvc") {
                "msvc"
            } else {
                "none"
            };
            (std::env::consts::ARCH.to_string(), std::env::consts::OS.to_string(), abi.to_string())
        }
    }
}

/// Pointer width in bits for a Zig/Rust architecture name.
pub fn pointer_width(arch: &str) -> u64 {
    match arch {
        "msp430" | "avr" => 16,
        "x86" | "i386" | "i686" | "arm" | "armeb" | "thumb" | "thumbeb" | "riscv32" | "wasm32" | "mips" | "mipsel" | "powerpc" | "powerpcle" | "sparc"
        | "hexagon" | "csky" | "xtensa" | "m68k" | "loongarch32" | "arc" | "lanai" | "xcore" => 32,
        _ => 64,
    }
}

fn triple_parts(triple: &str) -> (&str, &str) {
    let mut it = triple.split('-');
    let arch = it.next().unwrap_or("");
    let os = it.next().unwrap_or("");
    (arch, os)
}

/// A `libs` entry on the link line: an object or library file and a `-` option as they are, else `-l<name>`.
fn link_arg(cmd: &mut Command, lib: &str) {
    if lib.starts_with('-') {
        // A link-file line may hold an option and its value (`-framework Metal`).
        cmd.args(lib.split_whitespace());
    } else if Path::new(lib).is_absolute() {
        cmd.arg(lib);
    } else {
        cmd.arg(format!("-l{lib}"));
    }
}

impl Toolchain {
    /// Picks the C toolchain. `cc` is `zig`, `clang`, `gcc` or a path (default: `$VEX_CC`, else
    /// auto: managed/bundled zig, zig on PATH, clang, gcc). `target` is a `--target` value (default
    /// `$VEX_TARGET`). With `install`, CI builds fetch missing Zig before considering system compilers.
    pub fn select(cc: Option<&str>, target: Option<&str>, install: bool) -> Result<Toolchain, String> {
        let env_cc = std::env::var("VEX_CC").ok().filter(|s| !s.is_empty());
        let env_target = std::env::var("VEX_TARGET").ok().filter(|s| !s.is_empty());
        let cc = cc.map(str::to_string).or(env_cc);
        let target = resolve_target(target.map(str::to_string).or(env_target).as_deref().unwrap_or(""))?;

        let zig = |why: &str| -> Result<PathBuf, String> {
            if let Some(z) = find_zig() {
                return Ok(z);
            }
            if install {
                eprintln!("note: {why}; downloading zig {ZIG_VERSION} (one-time, ~55 MB)");
                return install_zig();
            }
            Err(format!("{why}, but zig was not found; run `vex toolchain install`"))
        };

        let (kind, program) = match cc.as_deref() {
            Some("zig") => (CcKind::Zig, zig("zig was requested")?),
            Some("clang") => (CcKind::Clang, which("clang").ok_or("`clang` is not on PATH")?),
            Some("gcc") => (CcKind::Gcc, which("gcc").ok_or("`gcc` is not on PATH")?),
            Some("cc") => (CcKind::Gcc, which("cc").ok_or("`cc` is not on PATH")?),
            Some(path) => {
                let p = PathBuf::from(path);
                let p = if p.components().count() == 1 { which(path).ok_or(format!("`{path}` is not on PATH"))? } else { p };
                let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
                let kind = if name.starts_with("zig") {
                    CcKind::Zig
                } else if name.contains("clang") {
                    CcKind::Clang
                } else {
                    CcKind::Gcc
                };
                (kind, p)
            }
            None if target.is_some() => (CcKind::Zig, zig("cross-compiling needs zig")?),
            None if install && matches!(std::env::var("CI").as_deref(), Ok("true" | "1")) => {
                (CcKind::Zig, zig("CI builds default to zig")?)
            }
            None => {
                if let Some(z) = find_zig() {
                    (CcKind::Zig, z)
                } else if let Some(c) = which("clang") {
                    (CcKind::Clang, c)
                } else if let Some(g) = which("gcc") {
                    (CcKind::Gcc, g)
                } else {
                    (CcKind::Zig, zig("no C compiler found")?)
                }
            }
        };
        if let Some(t) = &target
            && kind != CcKind::Zig
        {
            return Err(format!("cross-compiling to `{t}` needs zig (drop `--cc`, or run `vex toolchain install`)"));
        }
        Ok(Toolchain { kind, program, target })
    }

    /// The auto-detected native toolchain (no download), cached for the process. Used where no
    /// toolchain was configured, e.g. by the LSP.
    pub fn detect_default() -> Option<Toolchain> {
        static DEFAULT: OnceLock<Option<Toolchain>> = OnceLock::new();
        DEFAULT.get_or_init(|| Toolchain::select(None, None, false).ok()).clone()
    }

    pub fn is_native(&self) -> bool {
        self.target.is_none()
    }

    /// Target triple, or `native`.
    pub fn target_name(&self) -> &str {
        self.target.as_deref().unwrap_or("native")
    }

    /// Whether binaries for this target can be executed on the host.
    pub fn runs_on_host(&self) -> bool {
        match &self.target {
            None => true,
            Some(t) => {
                let (arch, os) = triple_parts(t);
                arch == std::env::consts::ARCH && os == std::env::consts::OS
            }
        }
    }

    /// `(arch, os)` of the build target in Zig spelling (`aarch64`, `macos`), the host's when native.
    pub fn target_arch_os(&self) -> (&str, &str) {
        match &self.target {
            Some(t) => triple_parts(t),
            None => (std::env::consts::ARCH, std::env::consts::OS),
        }
    }

    pub fn is_windows(&self) -> bool {
        match &self.target {
            Some(t) => triple_parts(t).1 == "windows",
            None => cfg!(windows),
        }
    }

    pub fn is_macos(&self) -> bool {
        self.target_arch_os().1 == "macos"
    }

    /// Shared library file name for `name` on this target (`lib<name>.so`, `lib<name>.dylib`, `<name>.dll`).
    pub fn shared_lib_name(&self, name: &str) -> String {
        if self.is_windows() {
            format!("{name}.dll")
        } else if self.is_macos() {
            format!("lib{name}.dylib")
        } else {
            format!("lib{name}.so")
        }
    }

    pub fn is_wasm(&self) -> bool {
        self.target.as_deref().is_some_and(|t| triple_parts(t).0 == "wasm32")
    }

    /// `long` is 32 bits on Windows (LLP64) and 32-bit targets (ILP32, including wasm32).
    pub fn long_is_32(&self) -> bool {
        self.is_windows() || pointer_width(self.target_arch_os().0) == 32
    }

    /// Executable file name for `stem` on this target (`.exe` on Windows, `.wasm` on WebAssembly).
    pub fn exe_name(&self, stem: &Path) -> PathBuf {
        if stem.extension().is_none() {
            if self.is_windows() {
                return stem.with_extension("exe");
            }
            if self.is_wasm() {
                return stem.with_extension("wasm");
            }
        }
        stem.to_path_buf()
    }

    /// Human-readable description, e.g. `zig cc (/usr/bin/zig) -> x86_64-linux-musl`.
    pub fn describe(&self) -> String {
        let name = match self.kind {
            CcKind::Zig => "zig cc",
            CcKind::Clang => "clang",
            CcKind::Gcc => "gcc",
        };
        format!("{name} ({}) -> {}", self.program.display(), self.target_name())
    }

    /// `(compile flags, link flags)` a release build adds for `opt`, after the `-O2 -DNDEBUG` of every release
    /// build (so a later `-O` wins) and before the user's `cflags`.
    pub fn release_flags(&self, opt: Optimize) -> (Vec<String>, Vec<String>) {
        let level = match opt {
            Optimize::Balanced => "-O2",
            Optimize::Speed => "-O3",
            Optimize::Size => "-Os",
            Optimize::BuildTime => "-O1",
        };
        let mut cflags = vec![level.to_string()];
        let mut link = Vec::new();
        if opt == Optimize::Size {
            cflags.extend(["-ffunction-sections".to_string(), "-fdata-sections".to_string()]);
            link.push(if self.target_arch_os().1 == "macos" { "-Wl,-dead_strip" } else { "-Wl,--gc-sections" }.to_string());
        }
        if matches!(opt, Optimize::Balanced | Optimize::Size)
            && let Some(lto) = self.lto_flag()
        {
            cflags.push(lto.to_string());
            // LTO generates code at link time, at the link command's optimization level.
            link.extend([level.to_string(), lto.to_string()]);
        }
        (cflags, link)
    }

    /// The link-time optimization flag (`-flto=thin`, gcc `-flto=auto`) when this toolchain can link LTO
    /// objects for its target, found by building a two-file probe once per toolchain (cached in
    /// `$VEX_HOME/cache/probes/`). zig cannot for Windows and macOS targets; system clang may lack an LTO linker.
    fn lto_flag(&self) -> Option<&'static str> {
        let flag = if self.kind == CcKind::Gcc { "-flto=auto" } else { "-flto=thin" };
        static MEMO: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
        let memo = MEMO.get_or_init(|| Mutex::new(HashMap::new()));
        let stamp = std::fs::metadata(&self.program).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
        let key = format!("{}|{stamp}", self.cache_tag());
        if let Some(ok) = memo.lock().unwrap().get(&key) {
            return ok.then_some(flag);
        }
        let dir = vex_home().join("cache/probes");
        let file = dir.join(format!("lto-{:016x}", crate::vmm::fnv1a_64(key.as_bytes())));
        let ok = match std::fs::read_to_string(&file).as_deref() {
            Ok("1") => true,
            Ok("0") => false,
            _ => {
                let ok = self.probe_lto(&dir, flag);
                let _ = std::fs::create_dir_all(&dir);
                let tmp = file.with_extension(format!("tmp{}", std::process::id()));
                if std::fs::write(&tmp, if ok { "1" } else { "0" }).is_ok() {
                    let _ = std::fs::rename(&tmp, &file);
                }
                ok
            }
        };
        memo.lock().unwrap().insert(key, ok);
        ok.then_some(flag)
    }

    /// Compiles two C files with `flag` and links them (a cross-unit call, `-lm` via `system_libs`).
    fn probe_lto(&self, dir: &Path, flag: &str) -> bool {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let work = dir.join(format!("lto-{}-{}", std::process::id(), SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        if std::fs::create_dir_all(&work).is_err() {
            return false;
        }
        let files = [("a", "int vx_probe_f(int x);\nint main(void) { return vx_probe_f(0); }\n"), ("b", "int vx_probe_f(int x) { return x; }\n")];
        let ok = files.iter().all(|(name, code)| {
            let c = work.join(format!("{name}.c"));
            std::fs::write(&c, code).is_ok() && {
                let mut cmd = self.command();
                cmd.args(["-std=c23", "-O2", flag, "-c"]).arg(&c).arg("-o").arg(work.join(format!("{name}.o")));
                cmd.stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
            }
        }) && {
            let mut cmd = self.command();
            cmd.args(["-O2", flag]).arg(work.join("a.o")).arg(work.join("b.o")).arg("-o").arg(self.exe_name(&work.join("probe")));
            if self.is_wasm() {
                cmd.arg("-mexec-model=reactor");
            }
            for l in self.system_libs() {
                cmd.arg(format!("-l{l}"));
            }
            cmd.stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
        };
        let _ = std::fs::remove_dir_all(&work);
        ok
    }

    /// Stable string identifying compiler + target, for build and header caches.
    pub fn cache_tag(&self) -> String {
        format!("{:?}|{}|{}", self.kind, self.program.display(), self.target_name())
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(&self.program);
        if self.kind == CcKind::Zig {
            cmd.arg("cc");
            cmd.env_remove("ZIG_PROGRESS");
            if let Some(t) = &self.target {
                cmd.args(["-target", t]);
            }
        }
        cmd
    }

    fn cxx_command(&self) -> Result<Command, String> {
        match self.kind {
            CcKind::Zig => {
                let mut cmd = Command::new(&self.program);
                cmd.arg("c++");
                cmd.env_remove("ZIG_PROGRESS");
                if let Some(t) = &self.target {
                    cmd.args(["-target", t]);
                }
                Ok(cmd)
            }
            CcKind::Clang => {
                let prog = self
                    .program
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| self.program.with_file_name(format!("{n}++")))
                    .filter(|p| p.exists())
                    .or_else(|| which("clang++"))
                    .ok_or_else(|| "no `clang++` found for C++ interop".to_string())?;
                Ok(Command::new(prog))
            }
            CcKind::Gcc => {
                let prog = self
                    .program
                    .file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| self.program.with_file_name(n.replacen("gcc", "g++", 1)))
                    .filter(|p| p.exists() && p != &self.program)
                    .or_else(|| which("g++"))
                    .ok_or_else(|| "no `g++` found for C++ interop".to_string())?;
                Ok(Command::new(prog))
            }
        }
    }

    fn base_cxx_flags(&self, cmd: &mut Command, release: bool, cpp_std: &str, include_dirs: &[PathBuf], cxxflags: &[String]) {
        let std_flag = if cpp_std.is_empty() { "c++20" } else { cpp_std };
        cmd.arg(format!("-std={std_flag}"));
        if self.needs_pthread_flag() {
            cmd.arg("-pthread");
        }
        if release {
            cmd.args(["-O2", "-DNDEBUG"]);
        } else {
            cmd.args(["-g", "-O0"]);
            if self.kind == CcKind::Zig {
                cmd.arg("-fno-sanitize=undefined");
            }
        }
        for d in include_dirs {
            let d = if d.as_os_str().is_empty() { PathBuf::from(".") } else { crate::driver::clean_path(d.clone()) };
            cmd.arg("-I").arg(d);
        }
        cmd.args(cxxflags);
    }

    /// Compiles one vendored C++ file to `obj`, writing its dependency file. Third-party code: always
    /// optimized, without warnings or the debug sanitizer.
    #[allow(clippy::too_many_arguments)]
    pub fn compile_cpp_object(
        &self,
        src: &Path,
        obj: &Path,
        release: bool,
        std: &str,
        include_dirs: &[PathBuf],
        cxxflags: &[String],
        progress: &Progress,
    ) -> Result<(), String> {
        // A `.c` entry is C (a C++ library's C dependency), so its symbols keep their C names.
        let mut cmd = if src.extension().is_some_and(|e| e == "c") {
            let mut c = self.command();
            self.base_flags(&mut c, release, include_dirs, &[]);
            c.arg("-std=gnu11");
            c
        } else {
            let mut cxx = self.cxx_command()?;
            self.base_cxx_flags(&mut cxx, release, std, include_dirs, cxxflags);
            cxx
        };
        cmd.args(["-O2", "-w"]);
        if self.kind == CcKind::Zig {
            cmd.arg("-fno-sanitize=undefined");
        }
        cmd.arg("-c").arg("-MMD").arg("-MF").arg(dep_file(obj)).arg(src).arg("-o").arg(obj);
        progress.verbose_cmd(&cmd);
        match run_cc_command(&mut cmd, progress) {
            Ok(s) if s.success() => Ok(()),
            Ok(_) => Err(format!("C++ compiler failed to compile `{}`", src.display())),
            Err(e) => Err(format!("could not run the C++ compiler: {e}")),
        }
    }

    /// Compiles and links generated C23 into an executable.
    pub fn compile(&self, job: &CcJob) -> Result<(), String> {
        let cc_label = self.short_name();
        let profile = if job.release { "release" } else { "debug" };
        let c_name = job.c_file.file_name().and_then(|n| n.to_str()).unwrap_or("program.c");
        if let Some(shim) = &job.cpp_shim {
            let c_obj = job.c_file.with_extension("o");
            let cpp_file = job.c_file.with_extension("cpp");
            let cpp_obj = job.c_file.with_extension("cpp.o");
            write_if_changed(&cpp_file, shim.code)?;

            {
                let mut g = job.progress.timed_phase("Compiling", format!("{c_name} ({profile}, {cc_label})"), "cc compile");
                g.set_note(format!("{profile}, {cc_label}"));
                let mut c_cmd = self.command();
                self.base_flags(&mut c_cmd, job.release, &job.include_dirs, &job.cflags);
                c_cmd.arg("-c").arg("-MMD").arg("-MF").arg(dep_file(job.c_file)).arg(job.c_file).arg("-o").arg(&c_obj);
                job.progress.verbose_cmd(&c_cmd);
                match run_cc_command(&mut c_cmd, &job.progress) {
                    Ok(s) if s.success() => {}
                    Ok(_) => return Err(format!("C compiler failed to compile the generated C code ({})", job.c_file.display())),
                    Err(e) => return Err(format!("could not run `{}`: {e}", self.program.display())),
                }
            }

            {
                let mut g = job.progress.timed_phase("Compiling", format!("C++ shim ({profile}, {cc_label})"), "c++ shim");
                g.set_note(shim.std.to_string());
                let mut all_inc = job.include_dirs.clone();
                for d in shim.include_dirs {
                    if !all_inc.contains(d) {
                        all_inc.push(d.clone());
                    }
                }
                let mut cxx_cmd = self.cxx_command()?;
                self.base_cxx_flags(&mut cxx_cmd, job.release, shim.std, &all_inc, shim.cxxflags);
                cxx_cmd.arg("-c").arg(&cpp_file).arg("-o").arg(&cpp_obj);
                job.progress.verbose_cmd(&cxx_cmd);
                match run_cc_command(&mut cxx_cmd, &job.progress) {
                    Ok(s) if s.success() => {}
                    Ok(_) => return Err(format!("C++ compiler failed to compile the generated C++ shim ({})", cpp_file.display())),
                    Err(e) => return Err(format!("could not run C++ compiler: {e}")),
                }
            }

            let exe_name = job.exe.file_name().and_then(|n| n.to_str()).unwrap_or("binary");
            let _g = job.progress.timed_phase("Linking", exe_name, "link");
            let mut link = self.cxx_command()?;
            if !job.release && self.kind == CcKind::Zig {
                link.arg("-fno-sanitize=undefined");
            }
            if self.needs_pthread_flag() {
                link.arg("-pthread");
            }
            link.arg(&c_obj).arg(&cpp_obj).arg("-o").arg(job.exe);
            for d in &job.lib_dirs {
                link.arg("-L").arg(crate::driver::clean_path(d.clone()));
            }
            if !job.libs.is_empty()
                && let Some(rpath) = self.origin_rpath_flag()
            {
                link.arg(rpath);
            }
            for l in &job.libs {
                link_arg(&mut link, l);
            }
            for l in self.system_libs() {
                link.arg(format!("-l{l}"));
            }
            job.progress.verbose_cmd(&link);
            let res = match run_cc_command(&mut link, &job.progress) {
                Ok(s) if s.success() => Ok(()),
                Ok(_) => Err(format!("C++ linker failed to link `{}`", job.exe.display())),
                Err(e) => Err(format!("could not run C++ linker: {e}")),
            };
            let _ = std::fs::remove_file(&c_obj);
            let _ = std::fs::remove_file(&cpp_obj);
            return res;
        }
        let mut g = job.progress.timed_phase("Compiling", format!("{c_name} ({profile}, {cc_label})"), "cc compile & link");
        g.set_note(format!("{profile}, {cc_label}"));
        let mut cmd = self.command();
        self.base_flags(&mut cmd, job.release, &job.include_dirs, &job.cflags);
        if self.is_wasm() {
            cmd.arg("-mexec-model=reactor");
        }
        cmd.arg("-MMD").arg("-MF").arg(dep_file(job.c_file)).arg(job.c_file).arg("-o").arg(job.exe);
        for d in &job.lib_dirs {
            cmd.arg("-L").arg(crate::driver::clean_path(d.clone()));
        }
        if !job.libs.is_empty()
            && let Some(rpath) = self.origin_rpath_flag()
        {
            cmd.arg(rpath);
        }
        for l in &job.libs {
            link_arg(&mut cmd, l);
        }
        for l in self.system_libs() {
            cmd.arg(format!("-l{l}"));
        }
        job.progress.verbose_cmd(&cmd);
        match run_cc_command(&mut cmd, &job.progress) {
            Ok(s) if s.success() => Ok(()),
            Ok(_) => Err(format!("C compiler failed to compile the generated C code ({})", job.c_file.display())),
            Err(e) => Err(format!("could not run `{}`: {e}", self.program.display())),
        }
    }

    /// Compiles generated C23 into a static library: `job.exe` is the archive path (`lib<name>.a`); the object
    /// file goes next to it. Archives with `zig ar` for zig, else `ar` (or `llvm-ar`) from PATH.
    pub fn compile_static_lib(&self, job: &CcJob) -> Result<(), String> {
        let cc_label = self.short_name();
        let profile = if job.release { "release" } else { "debug" };
        let c_name = job.c_file.file_name().and_then(|n| n.to_str()).unwrap_or("lib.c");
        let obj = job.exe.with_extension("o");
        {
            let mut g = job.progress.timed_phase("Compiling", format!("{c_name} ({profile}, {cc_label})"), "cc compile");
            g.set_note(format!("{profile}, {cc_label}"));
            let mut cmd = self.command();
            self.base_flags(&mut cmd, job.release, &job.include_dirs, &job.cflags);
            if !self.is_windows() && !self.is_wasm() {
                cmd.arg("-fPIC");
            }
            cmd.arg("-c").arg("-MMD").arg("-MF").arg(dep_file(job.c_file)).arg(job.c_file).arg("-o").arg(&obj);
            job.progress.verbose_cmd(&cmd);
            match run_cc_command(&mut cmd, &job.progress) {
                Ok(s) if s.success() => {}
                Ok(_) => return Err(format!("C compiler failed to compile the generated C code ({})", job.c_file.display())),
                Err(e) => return Err(format!("could not run `{}`: {e}", self.program.display())),
            }
        }
        let mut objs = vec![obj];
        if let Some(shim) = &job.cpp_shim {
            let mut g = job.progress.timed_phase("Compiling", format!("C++ shim ({profile}, {cc_label})"), "c++ shim");
            g.set_note(shim.std.to_string());
            let cpp_file = job.c_file.with_extension("cpp");
            let cpp_obj = job.exe.with_extension("cpp.o");
            write_if_changed(&cpp_file, shim.code)?;
            let mut all_inc = job.include_dirs.clone();
            for d in shim.include_dirs {
                if !all_inc.contains(d) {
                    all_inc.push(d.clone());
                }
            }
            let mut cxx_cmd = self.cxx_command()?;
            self.base_cxx_flags(&mut cxx_cmd, job.release, shim.std, &all_inc, shim.cxxflags);
            cxx_cmd.arg("-c").arg(&cpp_file).arg("-o").arg(&cpp_obj);
            job.progress.verbose_cmd(&cxx_cmd);
            match run_cc_command(&mut cxx_cmd, &job.progress) {
                Ok(s) if s.success() => {}
                Ok(_) => return Err(format!("C++ compiler failed to compile the generated C++ shim ({})", cpp_file.display())),
                Err(e) => return Err(format!("could not run C++ compiler: {e}")),
            }
            objs.push(cpp_obj);
        }
        let lib_name = job.exe.file_name().and_then(|n| n.to_str()).unwrap_or("lib.a");
        let _g = job.progress.timed_phase("Archiving", lib_name, "archive");
        let _ = std::fs::remove_file(job.exe);
        let mut ar = match self.kind {
            CcKind::Zig => {
                let mut c = Command::new(&self.program);
                c.arg("ar");
                c.env_remove("ZIG_PROGRESS");
                c
            }
            _ => Command::new(which("ar").or_else(|| which("llvm-ar")).ok_or("no `ar` or `llvm-ar` on PATH to create a static library")?),
        };
        ar.arg("rcs").arg(job.exe).args(&objs);
        job.progress.verbose_cmd(&ar);
        match run_cc_command(&mut ar, &job.progress) {
            Ok(s) if s.success() => Ok(()),
            Ok(_) => Err(format!("could not create the static library `{}`", job.exe.display())),
            Err(e) => Err(format!("could not run the archiver: {e}")),
        }
    }

    /// Compiles generated C23 (plus optional C++ shim and link libraries) into a platform shared library
    /// (`lib<name>.so` on Linux/Unix, `lib<name>.dylib` on macOS, `<name>.dll` on Windows).
    pub fn compile_shared_lib(&self, job: &CcJob) -> Result<(), String> {
        let cc_label = self.short_name();
        let profile = if job.release { "release" } else { "debug" };
        let c_name = job.c_file.file_name().and_then(|n| n.to_str()).unwrap_or("lib.c");
        let shared_flag = if self.is_macos() { "-dynamiclib" } else { "-shared" };
        if let Some(shim) = &job.cpp_shim {
            let c_obj = job.exe.with_extension("c.o");
            let cpp_file = job.c_file.with_extension("cpp");
            let cpp_obj = job.exe.with_extension("cpp.o");
            {
                let mut g = job.progress.timed_phase("Compiling", format!("{c_name} ({profile}, {cc_label})"), "cc compile");
                g.set_note(format!("{profile}, {cc_label}"));
                let mut cmd = self.command();
                self.base_flags(&mut cmd, job.release, &job.include_dirs, &job.cflags);
                if !self.is_windows() {
                    cmd.arg("-fPIC");
                }
                cmd.arg("-c").arg("-MMD").arg("-MF").arg(dep_file(job.c_file)).arg(job.c_file).arg("-o").arg(&c_obj);
                job.progress.verbose_cmd(&cmd);
                match run_cc_command(&mut cmd, &job.progress) {
                    Ok(s) if s.success() => {}
                    Ok(_) => return Err(format!("C compiler failed to compile the generated C code ({})", job.c_file.display())),
                    Err(e) => return Err(format!("could not run `{}`: {e}", self.program.display())),
                }
            }
            {
                let mut g = job.progress.timed_phase("Compiling", format!("C++ shim ({profile}, {cc_label})"), "c++ shim");
                g.set_note(shim.std.to_string());
                write_if_changed(&cpp_file, shim.code)?;
                let mut all_inc = job.include_dirs.clone();
                for d in shim.include_dirs {
                    if !all_inc.contains(d) {
                        all_inc.push(d.clone());
                    }
                }
                let mut cxx_cmd = self.cxx_command()?;
                self.base_cxx_flags(&mut cxx_cmd, job.release, shim.std, &all_inc, shim.cxxflags);
                if !self.is_windows() {
                    cxx_cmd.arg("-fPIC");
                }
                cxx_cmd.arg("-c").arg(&cpp_file).arg("-o").arg(&cpp_obj);
                job.progress.verbose_cmd(&cxx_cmd);
                match run_cc_command(&mut cxx_cmd, &job.progress) {
                    Ok(s) if s.success() => {}
                    Ok(_) => return Err(format!("C++ compiler failed to compile the generated C++ shim ({})", cpp_file.display())),
                    Err(e) => return Err(format!("could not run C++ compiler: {e}")),
                }
            }
            let lib_name = job.exe.file_name().and_then(|n| n.to_str()).unwrap_or("lib.so");
            let _g = job.progress.timed_phase("Linking", lib_name, "link");
            let mut link = self.cxx_command()?;
            link.arg(shared_flag);
            if !job.release && self.kind == CcKind::Zig {
                link.arg("-fno-sanitize=undefined");
            }
            if self.needs_pthread_flag() {
                link.arg("-pthread");
            }
            link.arg(&c_obj).arg(&cpp_obj).arg("-o").arg(job.exe);
            for d in &job.lib_dirs {
                link.arg("-L").arg(crate::driver::clean_path(d.clone()));
            }
            if !job.libs.is_empty()
                && let Some(rpath) = self.origin_rpath_flag()
            {
                link.arg(rpath);
            }
            for l in &job.libs {
                link_arg(&mut link, l);
            }
            for l in self.system_libs() {
                link.arg(format!("-l{l}"));
            }
            job.progress.verbose_cmd(&link);
            let res = match run_cc_command(&mut link, &job.progress) {
                Ok(s) if s.success() => Ok(()),
                Ok(_) => Err(format!("C++ linker failed to link shared library `{}`", job.exe.display())),
                Err(e) => Err(format!("could not run C++ linker: {e}")),
            };
            let _ = std::fs::remove_file(&c_obj);
            let _ = std::fs::remove_file(&cpp_obj);
            return res;
        }
        let mut g = job.progress.timed_phase("Compiling", format!("{c_name} ({profile}, {cc_label})"), "cc compile shared");
        g.set_note(format!("{profile}, {cc_label}"));
        let mut cmd = self.command();
        self.base_flags(&mut cmd, job.release, &job.include_dirs, &job.cflags);
        if !self.is_windows() {
            cmd.arg("-fPIC");
        }
        cmd.arg(shared_flag);
        cmd.arg("-MMD").arg("-MF").arg(dep_file(job.c_file)).arg(job.c_file).arg("-o").arg(job.exe);
        for d in &job.lib_dirs {
            cmd.arg("-L").arg(crate::driver::clean_path(d.clone()));
        }
        if !job.libs.is_empty()
            && let Some(rpath) = self.origin_rpath_flag()
        {
            cmd.arg(rpath);
        }
        for l in &job.libs {
            link_arg(&mut cmd, l);
        }
        for l in self.system_libs() {
            cmd.arg(format!("-l{l}"));
        }
        job.progress.verbose_cmd(&cmd);
        match run_cc_command(&mut cmd, &job.progress) {
            Ok(s) if s.success() => Ok(()),
            Ok(_) => Err(format!("C compiler failed to build shared library `{}` ({})", job.exe.display(), job.c_file.display())),
            Err(e) => Err(format!("could not run `{}`: {e}", self.program.display())),
        }
    }

    fn short_name(&self) -> &'static str {
        match self.kind {
            CcKind::Zig => "zig cc",
            CcKind::Clang => "clang",
            CcKind::Gcc => "gcc",
        }
    }

    /// Linux targets get `-pthread`: the job runtime (`parallel for`, `spawn`) uses pthreads, which older
    /// glibc (e.g. the 2.28 of the `linux` preset) keeps in a separate `libpthread`.
    /// Flags that remove C undefined behaviour Vex defines (see `docs/internals/toolchain.md`): signed
    /// overflow wraps (`-fwrapv`), pointer casts may alias (`-fno-strict-aliasing`), and on Linux large stack
    /// frames probe every page so they cannot jump over the guard page (`-fstack-clash-protection`; Windows
    /// probes by default, other targets do not support it).
    fn safety_flags(&self) -> &'static [&'static str] {
        if self.needs_pthread_flag() {
            &["-fwrapv", "-fno-strict-aliasing", "-fstack-clash-protection"]
        } else {
            &["-fwrapv", "-fno-strict-aliasing"]
        }
    }

    fn needs_pthread_flag(&self) -> bool {
        target_parts(self.target.as_deref()).1 == "linux"
    }

    /// Relative runtime library search path so executables find `[[runtime_libs]]` copied next to them
    /// (e.g. `libai_bridge.so`, `libMoltenVK.dylib`) even when moved to another machine or directory.
    fn origin_rpath_flag(&self) -> Option<&'static str> {
        match target_parts(self.target.as_deref()).1.as_str() {
            "linux" => Some("-Wl,-rpath,$ORIGIN"),
            "macos" => Some("-Wl,-rpath,@executable_path"),
            _ => None,
        }
    }

    /// System libraries every link gets: `libm` on Linux with clang/gcc (zig links it implicitly) and
    /// Winsock (`ws2_32`, used by `std.net`) and `crypt32` (the root certificate store, used by
    /// `std.tls.system_roots_pem`) on Windows. Unused import libraries add no DLL dependency.
    fn system_libs(&self) -> &'static [&'static str] {
        if self.is_windows() {
            &["ws2_32", "crypt32"]
        } else if self.needs_pthread_flag() && self.kind != CcKind::Zig {
            &["m"]
        } else {
            &[]
        }
    }

    /// Flags shared by whole-program and per-unit compiles.
    fn base_flags(&self, cmd: &mut Command, release: bool, include_dirs: &[PathBuf], cflags: &[String]) {
        cmd.args(["-std=c23", "-Wall", "-Wno-unused-variable", "-Wno-unused-but-set-variable"]);
        cmd.args(self.safety_flags());
        if self.needs_pthread_flag() {
            cmd.arg("-pthread");
        }
        if release {
            cmd.args(["-O2", "-DNDEBUG"]);
        } else {
            cmd.args(["-g", "-O0"]);
            if self.kind == CcKind::Zig {
                // zig cc enables trapping UBSan in debug builds; keep debug behaviour identical
                // across compilers.
                cmd.arg("-fno-sanitize=undefined");
            }
        }
        for d in include_dirs {
            let d = if d.as_os_str().is_empty() { PathBuf::from(".") } else { crate::driver::clean_path(d.clone()) };
            cmd.arg("-I").arg(d);
        }
        cmd.args(cflags);
    }

    /// Builds a `compile_commands.json` entry for `c_file` with the flags used to compile it.
    /// Uses `cc` for `zig cc` so C language servers (`clangd`, etc.) parse the command cleanly
    /// without stumbling over `zig`'s subcommand or zig-specific target triples.
    pub fn compile_command(
        &self,
        directory: &Path,
        c_file: &Path,
        release: bool,
        include_dirs: &[PathBuf],
        cflags: &[String],
    ) -> CompileCommand {
        let dir = abs_path(directory);
        let file = abs_path(c_file);
        let abs_includes: Vec<PathBuf> = include_dirs.iter().map(|d| abs_path(d)).collect();
        let mut probe = Command::new("cc");
        self.base_flags(&mut probe, release, &abs_includes, cflags);
        let compiler = match self.kind {
            CcKind::Zig => "cc".to_string(),
            CcKind::Clang | CcKind::Gcc => self.program.to_string_lossy().into_owned(),
        };
        let mut arguments = Vec::new();
        arguments.push(compiler);
        arguments.extend(probe.get_args().map(|a| a.to_string_lossy().into_owned()));
        arguments.push("-c".to_string());
        arguments.push(file.to_string_lossy().into_owned());
        CompileCommand {
            directory: dir.to_string_lossy().into_owned(),
            file: file.to_string_lossy().into_owned(),
            arguments,
        }
    }

    /// Incremental build: writes the header and units into `job.dir` (only when changed), compiles every unit
    /// whose object is missing or stale in parallel, and links. A unit's object is keyed by a hash of its code,
    /// the header, the flags, the toolchain and its `unit_keys` entry, and is also rebuilt when a local header it
    /// includes (from `-MMD`) is newer than the object.
    pub fn build_incremental(&self, job: &IncrementalJob) -> Result<IncrementalStats, String> {
        let obj_dir = job.dir.join("obj");
        std::fs::create_dir_all(&obj_dir).map_err(|e| format!("cannot create `{}`: {e}", obj_dir.display()))?;
        write_if_changed(&job.dir.join(job.header_name), job.header)?;
        let mut include_dirs = vec![job.dir.to_path_buf()];
        include_dirs.extend(job.include_dirs.iter().cloned());
        let mut probe = Command::new("cc");
        self.base_flags(&mut probe, job.release, &include_dirs, &job.cflags);
        let flags: Vec<String> = probe.get_args().map(|a| a.to_string_lossy().into_owned()).collect();

        let mut objects = Vec::new();
        let mut stale: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::new();
        for (name, code) in job.units {
            let c_file = job.dir.join(format!("{name}.c"));
            write_if_changed(&c_file, code)?;
            let mut key = Vec::new();
            for part in [job.header, code.as_str(), &flags.join("\x1f"), &self.cache_tag()] {
                key.extend_from_slice(part.as_bytes());
                key.push(0);
            }
            if let Some((_, k)) = job.unit_keys.iter().find(|(n, _)| n == name) {
                key.extend_from_slice(k.as_bytes());
            }
            let obj = obj_dir.join(format!("{name}-{:016x}.o", crate::vmm::fnv1a_64(&key)));
            let dep = obj.with_extension("d");
            if !object_fresh(&obj, &dep) {
                stale.push((c_file, obj.clone(), dep));
            }
            objects.push(obj);
        }

        let total_units = job.units.len();
        if !stale.is_empty() {
            let mut g = job.progress.timed_phase(
                "Compiling",
                format!("{}/{} units ({})", stale.len(), total_units, self.short_name()),
                "cc compile",
            );
            g.set_note(format!("{}/{} units, {}", stale.len(), total_units, self.short_name()));
            let total_stale = stale.len();
            job.progress.set_unit(0, total_stale, "");
            let jobs = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(total_stale.max(1));
            let next = std::sync::atomic::AtomicUsize::new(0);
            let done = std::sync::atomic::AtomicUsize::new(0);
            let errors: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
            std::thread::scope(|scope| {
                for _ in 0..jobs {
                    scope.spawn(|| {
                        loop {
                            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some((c_file, obj, dep)) = stale.get(i) else { break };
                            let unit_name = c_file.file_name().and_then(|n| n.to_str()).unwrap_or("unit.c");
                            let mut cmd = self.command();
                            self.base_flags(&mut cmd, job.release, &include_dirs, &job.cflags);
                            cmd.arg("-c").arg("-MMD").arg("-MF").arg(dep).arg(c_file).arg("-o").arg(obj);
                            job.progress.verbose_cmd(&cmd);
                            let res = match run_cc_command(&mut cmd, &job.progress) {
                                Ok(s) if s.success() => None,
                                Ok(_) => Some(format!("C compiler failed to compile the generated C code ({})", c_file.display())),
                                Err(e) => Some(format!("could not run `{}`: {e}", self.program.display())),
                            };
                            let finished = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                            job.progress.set_unit(finished, total_stale, unit_name);
                            if let Some(e) = res {
                                let _ = std::fs::remove_file(obj);
                                errors.lock().unwrap().push(e);
                            }
                        }
                    });
                }
            });
            if let Some(e) = errors.into_inner().unwrap().into_iter().next() {
                return Err(e);
            }
        } else {
            job.progress.record_timing(
                "cc compile",
                std::time::Duration::ZERO,
                Some(format!("0/{total_units} units, cached")),
            );
        }

        let mut cpp_compiled = 0usize;
        if let Some(shim) = &job.cpp_shim {
            let cpp_file = job.dir.join("vx_cpp_shim.cpp");
            write_if_changed(&cpp_file, shim.code)?;
            let mut all_inc = include_dirs.clone();
            for d in shim.include_dirs {
                if !all_inc.contains(d) {
                    all_inc.push(d.clone());
                }
            }
            let mut key = Vec::new();
            for part in [shim.code, shim.std, &shim.cxxflags.join("\x1f"), &self.cache_tag()] {
                key.extend_from_slice(part.as_bytes());
                key.push(0);
            }
            let obj = obj_dir.join(format!("vx_cpp_shim-{:016x}.o", crate::vmm::fnv1a_64(&key)));
            let dep = obj.with_extension("d");
            if !object_fresh(&obj, &dep) {
                let mut g = job.progress.timed_phase("Compiling", format!("vx_cpp_shim.cpp ({})", self.short_name()), "c++ shim");
                g.set_note(shim.std.to_string());
                let mut cxx_cmd = self.cxx_command()?;
                self.base_cxx_flags(&mut cxx_cmd, job.release, shim.std, &all_inc, shim.cxxflags);
                cxx_cmd.arg("-c").arg("-MMD").arg("-MF").arg(&dep).arg(&cpp_file).arg("-o").arg(&obj);
                job.progress.verbose_cmd(&cxx_cmd);
                match run_cc_command(&mut cxx_cmd, &job.progress) {
                    Ok(s) if s.success() => {}
                    Ok(_) => {
                        let _ = std::fs::remove_file(&obj);
                        return Err(format!("C++ compiler failed to compile the generated C++ shim ({})", cpp_file.display()));
                    }
                    Err(e) => {
                        let _ = std::fs::remove_file(&obj);
                        return Err(format!("could not run C++ compiler: {e}"));
                    }
                }
                cpp_compiled = 1;
            }
            objects.push(obj);
        }

        // Drop objects of old versions and of units that no longer exist.
        if let Ok(entries) = std::fs::read_dir(&obj_dir) {
            for e in entries.flatten() {
                let p = e.path();
                if !objects.contains(&p.with_extension("o")) {
                    let _ = std::fs::remove_file(&p);
                }
            }
        }

        let mut link_key = Vec::new();
        for part in objects.iter().map(|o| o.to_string_lossy().into_owned()).chain(job.lib_dirs.iter().map(|d| d.to_string_lossy().into_owned())).chain(job.libs.iter().cloned()).chain(job.link_flags.iter().cloned()).chain([self.cache_tag()]) {
            link_key.extend_from_slice(part.as_bytes());
            link_key.push(0);
        }
        let stamp = job.dir.join("link.stamp");
        let link_key = format!("{:016x} {}", crate::vmm::fnv1a_64(&link_key), job.exe.display());
        let linked = stale.is_empty() && cpp_compiled == 0 && job.exe.exists() && std::fs::read_to_string(&stamp).ok().as_deref() == Some(link_key.as_str());
        if !linked {
            let exe_name = job.exe.file_name().and_then(|n| n.to_str()).unwrap_or("binary");
            let _g = job.progress.timed_phase("Linking", exe_name, "link");
            let mut cmd = if job.cpp_shim.is_some() { self.cxx_command()? } else { self.command() };
            if !job.release && self.kind == CcKind::Zig {
                cmd.arg("-fno-sanitize=undefined");
            }
            if self.needs_pthread_flag() {
                cmd.arg("-pthread");
            }
            if self.is_wasm() {
                cmd.arg("-mexec-model=reactor");
            }
            cmd.args(&job.link_flags);
            cmd.args(&objects).arg("-o").arg(job.exe);
            for d in &job.lib_dirs {
                cmd.arg("-L").arg(crate::driver::clean_path(d.clone()));
            }
            if !job.libs.is_empty()
                && let Some(rpath) = self.origin_rpath_flag()
            {
                cmd.arg(rpath);
            }
            for l in &job.libs {
                link_arg(&mut cmd, l);
            }
            for l in self.system_libs() {
                cmd.arg(format!("-l{l}"));
            }
            job.progress.verbose_cmd(&cmd);
            match run_cc_command(&mut cmd, &job.progress) {
                Ok(s) if s.success() => {}
                Ok(_) => return Err(format!("linking `{}` failed", job.exe.display())),
                Err(e) => return Err(format!("could not run `{}`: {e}", self.program.display())),
            }
            let _ = std::fs::write(&stamp, &link_key);
        } else {
            job.progress.record_timing("link", std::time::Duration::ZERO, Some("cached".into()));
        }
        Ok(IncrementalStats { compiled: stale.len() + cpp_compiled, units: job.units.len() + usize::from(job.cpp_shim.is_some()), linked: !linked })
    }

    /// The toolchain that parses `@c_import` / `@cpp_import` headers for this one: itself, except for gcc,
    /// which cannot dump a clang AST. gcc builds parse with `clang` on PATH (it reads the same system headers,
    /// as gcc only builds natively), else zig; the generated C is still compiled and linked by gcc.
    pub fn header_parser(&self) -> Result<Toolchain, String> {
        if self.kind != CcKind::Gcc {
            return Ok(self.clone());
        }
        static PARSER: OnceLock<Option<Toolchain>> = OnceLock::new();
        PARSER
            .get_or_init(|| {
                let (kind, program) = match which("clang") {
                    Some(c) => (CcKind::Clang, c),
                    None => (CcKind::Zig, find_zig()?),
                };
                Some(Toolchain { kind, program, target: self.target.clone() })
            })
            .clone()
            .ok_or_else(|| "gcc cannot parse C headers for `@c_import` (it has no clang AST dump), and neither `clang` nor zig was found to do it; install clang or run `vex toolchain install`".to_string())
    }

    /// Runs clang's JSON AST dump (`-Xclang -ast-dump=json -fsyntax-only`) on `source` and returns
    /// the JSON bytes, through [`Toolchain::header_parser`] for gcc.
    pub fn dump_ast(&self, source: &str, include_dirs: &[PathBuf], cflags: &[String]) -> Result<Vec<u8>, String> {
        if self.kind == CcKind::Gcc {
            return self.header_parser()?.dump_ast(source, include_dirs, cflags);
        }
        let mut cmd = self.command();
        cmd.args(["-Xclang", "-ast-dump=json", "-fsyntax-only", "-std=c23", "-x", "c", "-"]);
        for dir in include_dirs {
            cmd.arg("-I").arg(crate::driver::clean_path(dir.clone()));
        }
        cmd.args(cflags);
        self.run_ast_dump(cmd, source)
    }

    /// Runs clang's C++ JSON AST dump (`-Xclang -ast-dump=json -fsyntax-only -x c++`) on `source`, through
    /// [`Toolchain::header_parser`] for gcc.
    pub fn dump_cpp_ast(&self, source: &str, include_dirs: &[PathBuf], cxxflags: &[String], cpp_std: &str) -> Result<Vec<u8>, String> {
        if self.kind == CcKind::Gcc {
            return self.header_parser()?.dump_cpp_ast(source, include_dirs, cxxflags, cpp_std);
        }
        let mut cmd = self.cxx_command()?;
        let std_flag = if cpp_std.is_empty() { "c++20" } else { cpp_std };
        cmd.args(["-Xclang", "-ast-dump=json", "-fsyntax-only", &format!("-std={std_flag}"), "-x", "c++", "-"]);
        for dir in include_dirs {
            cmd.arg("-I").arg(crate::driver::clean_path(dir.clone()));
        }
        cmd.args(cxxflags);
        self.run_ast_dump(cmd, source)
    }

    fn run_ast_dump(&self, mut cmd: Command, source: &str) -> Result<Vec<u8>, String> {
        // For Mach-O targets `zig cc -fsyntax-only` still creates an empty output file, `a.out` in the
        // current directory by default; send it to a temporary path instead.
        let stray = (self.kind == CcKind::Zig).then(|| {
            static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            std::env::temp_dir().join(format!("vex-ast-dump-{}-{n}.out", std::process::id()))
        });
        if let Some(p) = &stray {
            cmd.arg("-o").arg(p);
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("could not run `{}`: {e}", self.program.display()))?;
        {
            use std::io::Write;
            let mut stdin = child.stdin.take().unwrap();
            stdin.write_all(source.as_bytes()).map_err(|e| e.to_string())?;
        }
        let out = child.wait_with_output().map_err(|e| e.to_string());
        if let Some(p) = &stray {
            let _ = std::fs::remove_file(p);
        }
        let out = out?;
        let stderr = String::from_utf8_lossy(&out.stderr);
        // `zig cc -fsyntax-only` always fails while moving the (nonexistent) object file into its
        // cache; that error is harmless, so only real diagnostics count.
        let real_errors: Vec<&str> =
            stderr.lines().filter(|l| l.contains("error") && !l.contains("failed to rename")).take(3).collect();
        let ok = out.status.success() || (self.kind == CcKind::Zig && real_errors.is_empty() && !out.stdout.is_empty());
        if !ok {
            return Err(if real_errors.is_empty() { stderr.trim().to_string() } else { real_errors.join("\n") });
        }
        Ok(out.stdout)
    }
}

/// Runs a compiler, linker, or archiver command with piped stdio so child tools (notably
/// `zig cc`'s built-in `std.Progress`) do not attach to the TTY and fight Vex's live status line,
/// forwarding any diagnostics cleanly through `progress`.
fn run_cc_command(cmd: &mut Command, progress: &Progress) -> std::io::Result<std::process::ExitStatus> {
    cmd.stdin(Stdio::null());
    let out = cmd.output()?;
    progress.emit_command_output(&out.stdout, &out.stderr, out.status.success());
    Ok(out.status)
}

/// Writes `text` to `path` unless it already holds exactly that (keeps mtimes stable for unchanged files).
fn write_if_changed(path: &Path, text: &str) -> Result<(), String> {
    if std::fs::read(path).ok().as_deref() == Some(text.as_bytes()) {
        return Ok(());
    }
    std::fs::write(path, text).map_err(|e| format!("cannot write `{}`: {e}", path.display()))
}

fn abs_path(p: &Path) -> PathBuf {
    let p = if p.as_os_str().is_empty() { Path::new(".") } else { p };
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
}

/// Merges `entries` into a `compile_commands.json` database at `db_path`, pruning any previously
/// recorded entries whose source file no longer exists on disk, and writes the file only if changed.
pub fn update_compile_commands(db_path: &Path, entries: &[CompileCommand]) -> Result<(), String> {
    let mut by_file: BTreeMap<String, CompileCommand> = BTreeMap::new();
    if let Ok(text) = std::fs::read_to_string(db_path)
        && let Ok(existing) = serde_json::from_str::<Vec<CompileCommand>>(&text)
    {
        for entry in existing {
            if Path::new(&entry.file).is_file() {
                by_file.insert(entry.file.clone(), entry);
            }
        }
    }
    for entry in entries {
        by_file.insert(entry.file.clone(), entry.clone());
    }
    let merged: Vec<CompileCommand> = by_file.into_values().collect();
    let mut json = serde_json::to_string_pretty(&merged).map_err(|e| format!("cannot serialize `{}`: {e}", db_path.display()))?;
    json.push('\n');
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("cannot create `{}`: {e}", parent.display()))?;
    }
    write_if_changed(db_path, &json)
}

/// The `-MMD` dependency file a single-translation-unit compile (`compile`, `compile_static_lib`) writes
/// next to its C file: it lists the local headers the C code includes (`@c_import`ed ones and theirs).
pub fn dep_file(c_file: &Path) -> PathBuf {
    c_file.with_extension("d")
}

/// `true` when `obj` exists and no file listed in the `-MMD` dependency file `dep` is newer than it
/// (`false` when either file is missing).
pub fn object_fresh(obj: &Path, dep: &Path) -> bool {
    let Ok(obj_time) = std::fs::metadata(obj).and_then(|m| m.modified()) else { return false };
    let Ok(text) = std::fs::read_to_string(dep) else { return false };
    let Some((_, deps)) = text.split_once(": ") else { return false };
    let deps = deps.replace("\\\n", " ").replace("\\ ", "\u{1}");
    deps.split_whitespace().all(|d| {
        let d = d.replace('\u{1}', " ");
        std::fs::metadata(&d).and_then(|m| m.modified()).is_ok_and(|t| t <= obj_time)
    })
}

/// Vex's home directory: `$VEX_HOME`, else `~/.vex` (or `%USERPROFILE%\.vex` on Windows).
pub fn vex_home() -> PathBuf {
    if let Ok(p) = std::env::var("VEX_HOME")
        && !p.is_empty()
    {
        return PathBuf::from(p);
    }
    if let Ok(h) = std::env::var("HOME")
        && !h.is_empty()
    {
        return PathBuf::from(h).join(".vex");
    }
    if let Ok(h) = std::env::var("USERPROFILE")
        && !h.is_empty()
    {
        return PathBuf::from(h).join(".vex");
    }
    std::env::temp_dir().join("vex-home")
}

fn managed_zig_dir() -> PathBuf {
    vex_home().join("toolchain").join(format!("zig-{ZIG_VERSION}"))
}

fn zig_exe_name() -> &'static str {
    if cfg!(windows) { "zig.exe" } else { "zig" }
}

/// Finds a zig executable: the managed download, one bundled next to the `vex` binary
/// (`<bin>/zig/zig` or `<bin>/../lib/vex/zig/zig`), then `zig` on PATH.
pub fn find_zig() -> Option<PathBuf> {
    let managed = managed_zig_dir().join(zig_exe_name());
    if managed.is_file() {
        return Some(managed);
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(bin) = exe.parent()
    {
        for cand in [bin.join("zig").join(zig_exe_name()), bin.join("../lib/vex/zig").join(zig_exe_name())] {
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    which("zig")
}

/// Finds an executable on PATH.
pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

/// Downloads the pinned zig release into `~/.vex/toolchain/zig-<version>/` (verifying its sha256)
/// and returns the path of the zig executable. Uses `curl`, `sha256sum`/`shasum` and `tar`.
pub fn install_zig() -> Result<PathBuf, String> {
    let host = format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS);
    let Some((_, sha)) = ZIG_RELEASES.iter().find(|(h, _)| *h == host) else {
        return Err(format!("no pinned zig download for host `{host}`; install zig {ZIG_VERSION} yourself and put it on PATH"));
    };
    let dest = managed_zig_dir();
    let exe = dest.join(zig_exe_name());
    if exe.is_file() {
        return Ok(exe);
    }
    let parent = dest.parent().unwrap();
    std::fs::create_dir_all(parent).map_err(|e| format!("cannot create `{}`: {e}", parent.display()))?;
    let stem = format!("zig-{host}-{ZIG_VERSION}");
    let ext = if std::env::consts::OS == "windows" { "zip" } else { "tar.xz" };
    let url = format!("https://ziglang.org/download/{ZIG_VERSION}/{stem}.{ext}");
    let work = parent.join(format!(".download-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| format!("cannot create `{}`: {e}", work.display()))?;
    let result = (|| {
        let archive = work.join(format!("{stem}.{ext}"));
        run_tool(Command::new("curl").args(["-fL", "--progress-bar", "-o"]).arg(&archive).arg(&url), "curl")?;
        let actual = sha256_of(&archive)?;
        if actual != *sha {
            return Err(format!("checksum mismatch for {url}: expected {sha}, got {actual}"));
        }
        let unpack = if ext == "zip" {
            Command::new("tar").arg("-xf").arg(&archive).arg("-C").arg(&work).status()
        } else {
            Command::new("tar").arg("-xJf").arg(&archive).arg("-C").arg(&work).status()
        };
        match unpack {
            Ok(s) if s.success() => {}
            Ok(_) => return Err("`tar` failed while unpacking zig".into()),
            Err(e) => return Err(format!("could not run `tar` (needed to unpack zig): {e}")),
        }
        let _ = std::fs::remove_dir_all(&dest);
        std::fs::rename(work.join(&stem), &dest).map_err(|e| format!("cannot move zig into `{}`: {e}", dest.display()))?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&work);
    result?;
    if !exe.is_file() {
        return Err(format!("zig archive did not contain `{}`", exe.display()));
    }
    eprintln!("note: installed zig {ZIG_VERSION} to {}", dest.display());
    Ok(exe)
}

fn run_tool(cmd: &mut Command, name: &str) -> Result<(), String> {
    match cmd.status() {
        Ok(s) if s.success() => Ok(()),
        Ok(_) => Err(format!("`{name}` failed while installing zig")),
        Err(e) => Err(format!("could not run `{name}` (needed to install zig): {e}")),
    }
}

fn sha256_of(file: &Path) -> Result<String, String> {
    let out = Command::new("sha256sum")
        .arg(file)
        .output()
        .or_else(|_| Command::new("shasum").args(["-a", "256"]).arg(file).output())
        .or_else(|_| Command::new("certutil").args(["-hashfile"]).arg(file).arg("SHA256").output())
        .map_err(|e| format!("could not run `sha256sum`, `shasum` or `certutil`: {e}"))?;
    if !out.status.success() {
        return Err("checksum tool failed".into());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    if let Some(hex) = text.split_whitespace().find(|tok| tok.len() == 64 && tok.chars().all(|c| c.is_ascii_hexdigit())) {
        return Ok(hex.to_ascii_lowercase());
    }
    Ok(text.split_whitespace().next().unwrap_or("").to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_and_raw_triples_resolve() {
        let arch = std::env::consts::ARCH;
        assert_eq!(resolve_target("native").unwrap(), None);
        assert_eq!(resolve_target("").unwrap(), None);
        assert_eq!(resolve_target("linux").unwrap(), Some(format!("{arch}-linux-gnu.2.28")));
        assert_eq!(resolve_target("linux-static").unwrap(), Some(format!("{arch}-linux-musl")));
        assert_eq!(resolve_target("windows").unwrap().as_deref(), Some("x86_64-windows-gnu"));
        assert_eq!(resolve_target("wasm").unwrap().as_deref(), Some("wasm32-wasi-musl"));
        assert_eq!(resolve_target("riscv64-linux-musl").unwrap().as_deref(), Some("riscv64-linux-musl"));
        assert!(resolve_target("bogus").is_err());
    }

    #[test]
    fn target_properties() {
        let tc = |t: &str| Toolchain { kind: CcKind::Zig, program: "zig".into(), target: resolve_target(t).unwrap() };
        let win = tc("windows");
        assert!(win.is_windows() && win.long_is_32());
        assert_eq!(win.exe_name(Path::new("out/game")), PathBuf::from("out/game.exe"));
        let wasm = tc("wasm");
        assert!(wasm.is_wasm() && wasm.long_is_32() && !wasm.is_windows());
        assert_eq!(wasm.exe_name(Path::new("out/app")), PathBuf::from("out/app.wasm"));
        let musl = tc("linux-static");
        assert!(!musl.long_is_32());
        assert_eq!(musl.exe_name(Path::new("game")), PathBuf::from("game"));
        assert_eq!(musl.runs_on_host(), std::env::consts::OS == "linux");
        assert!(tc("native").runs_on_host());
    }

    #[test]
    fn compile_commands_format_and_merge() {
        let dir = std::env::temp_dir().join(format!("vex-ccdb-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.c");
        let b = dir.join("b.c");
        std::fs::write(&a, "int a(void) { return 1; }\n").unwrap();
        std::fs::write(&b, "int b(void) { return 2; }\n").unwrap();

        let zig = Toolchain { kind: CcKind::Zig, program: "/opt/zig/zig".into(), target: Some("x86_64-linux-gnu.2.28".into()) };
        let cmd_a = zig.compile_command(&dir, &a, false, std::slice::from_ref(&dir), &["-DFOO=1".into()]);
        assert_eq!(cmd_a.arguments[0], "cc");
        assert!(cmd_a.arguments.contains(&"-std=c23".to_string()));
        assert!(cmd_a.arguments.contains(&"-DFOO=1".to_string()));
        assert!(cmd_a.arguments.contains(&"-c".to_string()));
        assert_eq!(cmd_a.arguments.last().map(String::as_str), Some(cmd_a.file.as_str()));
        assert!(!cmd_a.arguments.iter().any(|x| x.contains("gnu.2.28")));

        let db = dir.join("compile_commands.json");
        update_compile_commands(&db, std::slice::from_ref(&cmd_a)).unwrap();
        let cmd_b = zig.compile_command(&dir, &b, true, &[], &[]);
        update_compile_commands(&db, std::slice::from_ref(&cmd_b)).unwrap();

        // Both entries are present and merged.
        let parsed: Vec<CompileCommand> = serde_json::from_str(&std::fs::read_to_string(&db).unwrap()).unwrap();
        assert_eq!(parsed.len(), 2);
        assert!(parsed.contains(&cmd_a));
        assert!(parsed.contains(&cmd_b));

        // Removing `a.c` prunes it on the next update.
        std::fs::remove_file(&a).unwrap();
        update_compile_commands(&db, std::slice::from_ref(&cmd_b)).unwrap();
        let parsed: Vec<CompileCommand> = serde_json::from_str(&std::fs::read_to_string(&db).unwrap()).unwrap();
        assert_eq!(parsed, vec![cmd_b]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn zig_commands_strip_zig_progress_env() {
        let zig = Toolchain { kind: CcKind::Zig, program: "/opt/zig/zig".into(), target: None };
        let cc = zig.command();
        assert!(cc.get_envs().any(|(k, v)| k == "ZIG_PROGRESS" && v.is_none()));
        let cxx = zig.cxx_command().unwrap();
        assert!(cxx.get_envs().any(|(k, v)| k == "ZIG_PROGRESS" && v.is_none()));
    }
}
