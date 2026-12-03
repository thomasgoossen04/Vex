//! Compiler torture & stress testing suite (`cargo test --test torture`).
//!
//! Combines:
//! - Standalone `.vx` torture cases under `tests/torture/cases/` (runnable directly with `vex run`/`vex check`)
//! - Programmatic edge-case & scale torture (`edge_cases`)
//! - Seeded mutation & crash fuzzing across lexer/parser/binder/analyzer/emitter/fmt/LSP (`mutator`)
//! - Seeded grammar-aware random program generation + strict C23 & UBSan verification (`generator`)
//!
//! Environment variables:
//! - `VEX_TORTURE_ITERS`: override iteration count for soak/ignored tests (and optionally scale fuzz runs)
//! - `VEX_TORTURE_SEED`: override the starting PRNG seed (u64) for reproducible fuzz runs

mod torture {
    pub mod edge_cases;
    pub mod generator;
    pub mod mutator;
}

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use vex::driver::{CompileConfig, Output, compile_project};

static SCRATCH_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Deterministic SplitMix64 PRNG (zero external dependencies, reproducible by seed).
#[derive(Clone, Debug)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }

    pub fn usize_below(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            return 0;
        }
        (self.next_u64() as usize) % bound
    }

    pub fn range_i32(&mut self, lo: i32, hi_inclusive: i32) -> i32 {
        let span = (hi_inclusive as i64 - lo as i64 + 1) as u64;
        lo + (self.next_u64() % span) as i32
    }

    pub fn chance(&mut self, num: usize, den: usize) -> bool {
        self.usize_below(den) < num
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.usize_below(items.len())]
    }
}

pub fn base_seed(default: u64) -> u64 {
    std::env::var("VEX_TORTURE_SEED")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(default)
}

pub fn torture_iters(default: usize) -> usize {
    std::env::var("VEX_TORTURE_ITERS")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(default)
}

/// Compile an in-memory `.vx` source string, falling back to disk for `std` and other imports.
pub fn compile_str(name: &str, text: &str) -> Output {
    compile_str_with_mode(name, text, false)
}

pub fn compile_str_with_mode(name: &str, text: &str, test_mode: bool) -> Output {
    let owned = text.to_string();
    let entry = PathBuf::from(name);
    let read = move |p: &Path| {
        if p == entry.as_path() {
            Some(owned.clone())
        } else {
            std::fs::read_to_string(p).ok()
        }
    };
    compile_project(
        Path::new(name),
        &read,
        &CompileConfig {
            test_mode,
            ..Default::default()
        },
    )
}

pub fn scratch_dir(tag: &str) -> PathBuf {
    let id = SCRATCH_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("vex-torture-{}-{tag}-{id}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("create torture scratch dir");
    dir
}

/// Checks that emitted C compiles cleanly under `clang -std=c23 -Wall -Wextra -pedantic -Werror`
/// and (when `check_zig` is true and `zig` is installed) under `zig cc -std=c23 ... -Werror`.
pub fn check_c_strict(c: &str, tag: &str, include_dirs: &[PathBuf], check_zig: bool) -> Result<(), String> {
    let dir = scratch_dir(tag);
    let file = dir.join("out.c");
    std::fs::write(&file, c).map_err(|e| format!("write C: {e}"))?;

    let mut cmd = Command::new("clang");
    cmd.args([
        "-std=c23",
        "-Wall",
        "-Wextra",
        "-pedantic",
        "-Werror",
        "-Wno-unused-variable",
        "-Wno-unused-but-set-variable",
        "-Wno-unused-parameter",
        "-fsyntax-only",
    ]);
    for inc in include_dirs {
        cmd.arg("-I").arg(inc);
    }
    let out = cmd.arg(&file).output().expect("clang must be installed to run torture tests");
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        let _ = std::fs::remove_dir_all(&dir);
        return Err(format!("clang -std=c23 -Werror failed:\n{stderr}"));
    }

    if check_zig && let Some(zig) = vex::toolchain::find_zig() {
        let mut zcmd = Command::new(zig);
        zcmd.args([
            "cc",
            "-std=c23",
            "-Wall",
            "-Wextra",
            "-pedantic",
            "-Werror",
            "-Wno-unused-variable",
            "-Wno-unused-but-set-variable",
            "-Wno-unused-parameter",
            "-c",
            "-o",
        ])
        .arg(dir.join("out.o"));
        for inc in include_dirs {
            zcmd.arg("-I").arg(inc);
        }
        let zout = zcmd.arg(&file).output().map_err(|e| format!("zig cc spawn: {e}"))?;
        if !zout.status.success() {
            let stderr = String::from_utf8_lossy(&zout.stderr).into_owned();
            let _ = std::fs::remove_dir_all(&dir);
            return Err(format!("zig cc -std=c23 -Werror failed:\n{stderr}"));
        }
    }

    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

/// Probes once whether `clang` on this host can link and run a minimal program with the given sanitizer flags.
fn probe_sanitizer(flags: &[&str]) -> bool {
    let dir = scratch_dir("san-probe");
    let c = dir.join("probe.c");
    let exe = dir.join("probe");
    let _ = std::fs::write(&c, "int main(void) { return 0; }\n");
    let mut cmd = Command::new("clang");
    cmd.arg("-std=c23").args(flags).arg("-o").arg(&exe).arg(&c);
    let ok = cmd.output().map(|o| o.status.success()).unwrap_or(false)
        && Command::new(&exe).output().map(|o| o.status.success()).unwrap_or(false);
    let _ = std::fs::remove_dir_all(&dir);
    ok
}

pub fn has_ubsan() -> bool {
    static HAS: OnceLock<bool> = OnceLock::new();
    *HAS.get_or_init(|| probe_sanitizer(&["-fsanitize=undefined", "-fno-sanitize-recover=all"]))
}

pub fn has_asan_ubsan() -> bool {
    static HAS: OnceLock<bool> = OnceLock::new();
    *HAS.get_or_init(|| probe_sanitizer(&["-fsanitize=address,undefined", "-fno-sanitize-recover=all"]))
}

/// Result of running a built test program.
pub struct RunOutput {
    pub success: bool,
    pub status: String,
    pub stdout: String,
    pub stderr: String,
}

/// Builds emitted C with `clang` and runs it, returning its exit status and output (`Err` only when
/// the build itself fails).
pub fn build_and_capture_c(
    c: &str,
    tag: &str,
    include_dirs: &[PathBuf],
    extra_cflags: &[&str],
) -> Result<RunOutput, String> {
    let dir = scratch_dir(tag);
    let c_file = dir.join("prog.c");
    let exe = dir.join("prog");
    std::fs::write(&c_file, c).map_err(|e| format!("write C: {e}"))?;

    let mut cmd = Command::new("clang");
    cmd.arg("-std=c23").args(extra_cflags).arg("-o").arg(&exe);
    for inc in include_dirs {
        cmd.arg("-I").arg(inc);
    }
    cmd.arg(&c_file);
    if cfg!(target_os = "linux") {
        cmd.args(["-lm", "-lpthread"]);
    }
    let build = cmd.output().map_err(|e| format!("clang spawn: {e}"))?;
    if !build.status.success() {
        let stderr = String::from_utf8_lossy(&build.stderr).into_owned();
        let _ = std::fs::remove_dir_all(&dir);
        return Err(format!("clang build failed:\n{stderr}"));
    }

    let run = Command::new(&exe).output().map_err(|e| format!("run exe: {e}"))?;
    let _ = std::fs::remove_dir_all(&dir);
    Ok(RunOutput {
        success: run.status.success(),
        status: run.status.to_string(),
        stdout: String::from_utf8_lossy(&run.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&run.stderr).into_owned(),
    })
}

/// Builds and runs emitted C with `clang`, returning stdout on success.
pub fn build_and_run_c(
    c: &str,
    tag: &str,
    include_dirs: &[PathBuf],
    extra_cflags: &[&str],
) -> Result<String, String> {
    let run = build_and_capture_c(c, tag, include_dirs, extra_cflags)?;
    if !run.success {
        return Err(format!(
            "execution failed (status: {}):\nstdout:\n{}\nstderr:\n{}",
            run.status, run.stdout, run.stderr
        ));
    }
    Ok(run.stdout)
}

/// Builds and runs emitted C both normally and with UBSan/ASan (when supported by host clang).
pub fn build_and_run_checked(out: &Output, tag: &str) -> Result<String, String> {
    let c = out
        .c_code
        .as_deref()
        .ok_or_else(|| format!("compilation failed:\n{}", out.render_diagnostics(false)))?;
    let stdout = build_and_run_c(c, &format!("{tag}-plain"), &out.package_roots, &[])?;

    if has_asan_ubsan() {
        let san_stdout = build_and_run_c(
            c,
            &format!("{tag}-asan-ubsan"),
            &out.package_roots,
            &["-fsanitize=address,undefined", "-fno-sanitize-recover=all", "-g"],
        )?;
        if san_stdout != stdout {
            return Err(format!(
                "stdout differed under ASan+UBSan!\nplain:\n{stdout}\nsanitized:\n{san_stdout}"
            ));
        }
    } else if has_ubsan() {
        let san_stdout = build_and_run_c(
            c,
            &format!("{tag}-ubsan"),
            &out.package_roots,
            &["-fsanitize=undefined", "-fno-sanitize-recover=all", "-g"],
        )?;
        if san_stdout != stdout {
            return Err(format!(
                "stdout differed under UBSan!\nplain:\n{stdout}\nsanitized:\n{san_stdout}"
            ));
        }
    }
    Ok(stdout)
}

/// Runs a closure on a dedicated thread with a larger stack (16 MiB) and catches panics.
pub fn run_isolated<F, R>(name: &str, f: F) -> Result<R, String>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let handle = std::thread::Builder::new()
        .name(name.to_string())
        .stack_size(16 * 1024 * 1024)
        .spawn(f)
        .map_err(|e| format!("spawn thread: {e}"))?;
    handle.join().map_err(|payload| {
        if let Some(s) = payload.downcast_ref::<&str>() {
            format!("compiler panicked: {s}")
        } else if let Some(s) = payload.downcast_ref::<String>() {
            format!("compiler panicked: {s}")
        } else {
            "compiler panicked (non-string payload)".to_string()
        }
    })
}

/// Auto-discovers and verifies every standalone `.vx` torture file in `tests/torture/cases/`.
///
/// Directives (leading `// torture: ...` comments):
/// - `// torture: run` (default): compile, strict C23 + zig cc check, build & run (plain + UBSan/ASan)
/// - `// torture: test`: compile in test mode, strict C23 + zig cc check, build & run tests (plain + UBSan/ASan)
/// - `// torture: check`: compile, strict C23 + zig cc check only
/// - `// torture: expect_fail`: must fail compilation cleanly with diagnostics (no panic)
/// - `// torture: expect_error: <code>`: with `expect_fail`, an error with this code (e.g. `E0515`)
///   must be among the diagnostics (repeatable)
/// - `// torture: expect_panic: <text>`: compile, build & run (plain + sanitizers); the program must
///   fail a Vex run-time check (stderr contains `vex panic: <text>`) instead of corrupting memory
/// - `// torture: known_unsound`: a memory-safety hole the compiler does not catch yet. It must still
///   compile (strict C23 check) but is never run, since it corrupts memory. When the compiler starts
///   rejecting it, the case fails: switch it to `expect_fail` + `expect_error`.
/// - `// torture: expect_stdout: <text>`: asserts stdout contains `<text>` (repeatable)
#[test]
fn torture_cases_directory() {
    let cases_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/torture/cases");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&cases_dir)
        .expect("tests/torture/cases must exist")
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("vx"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "expected at least one .vx file in tests/torture/cases");

    for path in files {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let src = std::fs::read_to_string(&path).expect("read torture case");
        let mut mode = "run";
        let mut expected_stdout: Vec<String> = Vec::new();
        let mut expected_errors: Vec<String> = Vec::new();
        let mut expected_panic: Option<String> = None;
        for line in src.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed.strip_prefix("// torture:") {
                let rest = rest.trim();
                if let Some(exp) = rest.strip_prefix("expect_stdout:") {
                    expected_stdout.push(exp.trim().to_string());
                } else if let Some(code) = rest.strip_prefix("expect_error:") {
                    expected_errors.push(code.trim().to_string());
                } else if let Some(msg) = rest.strip_prefix("expect_panic:") {
                    mode = "expect_panic";
                    expected_panic = Some(msg.trim().to_string());
                } else {
                    mode = match rest {
                        "run" => "run",
                        "test" => "test",
                        "check" => "check",
                        "expect_fail" => "expect_fail",
                        "known_unsound" => "known_unsound",
                        other => panic!("{}: unknown torture directive `{other}`", path.display()),
                    };
                }
            } else if !trimmed.is_empty() && !trimmed.starts_with("//") {
                break;
            }
        }

        // Formatter idempotence check on every case file.
        let fmt1 = vex::fmt::format_source(&src, vex::fmt::FormatOptions::default());
        let fmt2 = vex::fmt::format_source(&fmt1, vex::fmt::FormatOptions::default());
        assert_eq!(fmt1, fmt2, "{name}: formatter is not idempotent");

        let is_test = mode == "test";
        let out = compile_str_with_mode(&path.to_string_lossy(), &src, is_test);

        if mode == "expect_fail" {
            assert!(
                out.c_code.is_none() && out.diags.has_errors(),
                "{name}: expected compilation failure, but it succeeded"
            );
            let rendered = out.render_diagnostics(false);
            for code in &expected_errors {
                assert!(
                    out.diags.list.iter().any(|d| d.code == code.as_str()),
                    "{name}: expected error {code}, got:\n{rendered}"
                );
            }
            continue;
        }
        assert!(expected_errors.is_empty(), "{name}: `expect_error` needs `expect_fail`");

        if mode == "known_unsound" && out.c_code.is_none() {
            panic!(
                "{name}: this known memory-safety hole is now rejected by the compiler. Change the case to \
                 `// torture: expect_fail` + `// torture: expect_error: <code>`:\n{}",
                out.render_diagnostics(false)
            );
        }

        let c = out.c_code.as_deref().unwrap_or_else(|| {
            panic!("{name}: failed to compile:\n{}", out.render_diagnostics(false));
        });
        check_c_strict(c, &format!("case-{name}"), &out.package_roots, true)
            .unwrap_or_else(|e| panic!("{name}: C23 strict check failed:\n{e}\n--- emitted C ---\n{c}"));

        if mode == "expect_panic" {
            let msg = format!("vex panic: {}", expected_panic.as_deref().unwrap_or_default());
            let mut variants: Vec<(&str, Vec<&str>)> = vec![("plain", vec![])];
            if has_asan_ubsan() {
                variants.push(("asan-ubsan", vec!["-fsanitize=address,undefined", "-fno-sanitize-recover=all", "-g"]));
            }
            for (variant, flags) in variants {
                let run = build_and_capture_c(c, &format!("case-{name}-{variant}"), &out.package_roots, &flags)
                    .unwrap_or_else(|e| panic!("{name}: {e}"));
                assert!(
                    !run.success && run.stderr.contains(&msg),
                    "{name} ({variant}): expected a clean `{msg}` exit, got status {}:\nstderr:\n{}",
                    run.status,
                    run.stderr
                );
            }
        }

        if mode == "run" || mode == "test" {
            let stdout = build_and_run_checked(&out, &format!("case-{name}"))
                .unwrap_or_else(|e| panic!("{name}: runtime check failed:\n{e}"));
            for exp in &expected_stdout {
                assert!(
                    stdout.contains(exp),
                    "{name}: expected stdout to contain `{exp}`, got:\n{stdout}"
                );
            }
        }
    }
}
