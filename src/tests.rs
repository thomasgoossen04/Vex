//! Unit and end-to-end tests: C23 output for valid programs and Rust-style diagnostics for invalid ones.

use crate::diagnostics::Diagnostics;
use crate::driver::{compile, compile_str, compile_test_str, Output};
use crate::lexer::lex;
use crate::span::FileId;
use crate::token::TokenKind;
use std::path::{Path, PathBuf};
use std::process::Command;

fn codes(src: &str) -> Vec<&'static str> {
    let out = compile_str("test.vx", src);
    out.diags.list.iter().map(|d| d.code).collect()
}

fn c_of(src: &str) -> String {
    let out = compile_str("test.vx", src);
    match out.c_code {
        Some(c) => c,
        None => panic!("expected successful compile, got:\n{}", out.render_diagnostics(false)),
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vex-test-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn clang_strict(c: &str, name: &str) -> (bool, String) {
    clang_strict_with_includes(c, name, &[])
}

fn clang_strict_with_includes(c: &str, name: &str, include_dirs: &[PathBuf]) -> (bool, String) {
    let dir = scratch(name);
    let file = dir.join("out.c");
    std::fs::write(&file, c).unwrap();
    let mut cmd = Command::new("clang");
    cmd.args(["-std=c23", "-Wall", "-Wextra", "-pedantic", "-Werror", "-Wno-unused-variable", "-Wno-unused-but-set-variable", "-Wno-unused-parameter", "-fsyntax-only"]);
    for inc in include_dirs {
        cmd.arg("-I").arg(inc);
    }
    let out = cmd.arg(&file).output().expect("clang must be installed to run the tests");
    if !out.status.success() {
        return (false, String::from_utf8_lossy(&out.stderr).into_owned());
    }
    // The generated C must also be clean under zig cc (the default toolchain) when it is available.
    // (`zig cc -fsyntax-only` always fails on its object cache, so compile to an object instead.)
    if let Some(zig) = crate::toolchain::find_zig() {
        let mut zcmd = Command::new(zig);
        zcmd.args(["cc", "-std=c23", "-Wall", "-Wextra", "-pedantic", "-Werror", "-Wno-unused-variable", "-Wno-unused-but-set-variable", "-Wno-unused-parameter", "-c", "-o"])
            .arg(dir.join("out.o"));
        for inc in include_dirs {
            zcmd.arg("-I").arg(inc);
        }
        let out = zcmd.arg(&file).output().unwrap();
        if !out.status.success() {
            return (false, format!("zig cc: {}", String::from_utf8_lossy(&out.stderr)));
        }
    }
    (true, String::new())
}

fn build_and_run(out: &Output, name: &str) -> String {
    let dir = scratch(name);
    let c_file = dir.join("prog.c");
    let exe = dir.join("prog");
    std::fs::write(&c_file, out.c_code.as_ref().unwrap()).unwrap();
    let mut cmd = Command::new("clang");
    cmd.args(["-std=c23", "-o"]).arg(&exe);
    for inc in &out.package_roots {
        cmd.arg("-I").arg(inc);
    }
    if cfg!(target_os = "linux") {
        cmd.arg("-lm");
    }
    let status = cmd.arg(&c_file).status().unwrap();
    assert!(status.success());
    let run = Command::new(&exe).output().unwrap();
    assert!(
        run.status.success(),
        "{name} failed ({:?})\nstdout:\n{}\nstderr:\n{}",
        run.status,
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    String::from_utf8(run.stdout).unwrap()
}

#[test]
fn lexer_produces_tokens_and_spans() {
    let mut d = Diagnostics::default();
    let toks = lex(FileId(0), "mut int x = 0x1F; // hi\n x <<= 2;", &mut d);
    let kinds: Vec<_> = toks.iter().map(|t| t.kind.clone()).collect();
    assert_eq!(kinds[0], TokenKind::KwMut);
    assert_eq!(kinds[1], TokenKind::Ident("int".into()));
    assert_eq!(kinds[4], TokenKind::Int(31));
    assert!(kinds.contains(&TokenKind::ShlEq));
    assert_eq!(*kinds.last().unwrap(), TokenKind::Eof);
    assert_eq!((toks[2].span.start, toks[2].span.end), (8, 9));
    assert!(!d.has_errors());
}

#[test]
fn lexer_reports_unterminated_string() {
    let mut d = Diagnostics::default();
    lex(FileId(0), "\"abc", &mut d);
    assert_eq!(d.list[0].code, "E0102");
}

#[test]
fn basics_example_compiles_to_clean_c23_and_runs() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/basics/src/main.vx");
    let out = compile(&path, &|p| std::fs::read_to_string(p).ok(), &[]);
    let c = out.c_code.clone().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    assert!(c.contains("#include \"stdio.h\""));
    assert!(c.contains("static void basics_move(basics_Player* self, const basics_Vec2 dir);"));
    assert!(c.contains("basics_move(&hero, "));
    let (ok, err) = clang_strict(&c, "basics");
    assert!(ok, "clang rejected the generated C:\n{err}");
    let stdout = build_and_run(&out, "basics-run");
    assert!(stdout.contains("hero at (2.5, 1.2) hp=100"));
    assert!(stdout.ends_with("goodbye from defer\n"));
}

#[test]
fn showcase_multifile_example_compiles_tests_and_runs() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/showcase/src/main.vx");
    let read = |p: &Path| std::fs::read_to_string(p).ok();

    let out = compile(&path, &read, &[]);
    let c = out.c_code.as_ref().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    let (ok, err) = clang_strict_with_includes(c, "showcase", &out.package_roots);
    assert!(ok, "clang rejected showcase C:\n{err}\n{c}");
    let stdout = build_and_run(&out, "showcase-run");
    assert!(stdout.contains("=== Vex Language Showcase ==="), "{stdout}");
    assert!(stdout.contains("damage rolls total=67 (middle slice=34)"), "{stdout}");
    assert!(stdout.contains("boss despawned; stale handle lookup is null: yes (null)"), "{stdout}");
    assert!(stdout.contains("slot reused: boss=(idx=1,gen=1) chest=(idx=1,gen=3) equal=0"), "{stdout}");
    assert!(stdout.contains("saved loot: gold=45,potions=3"), "{stdout}");
    assert!(stdout.ends_with("=== Showcase finished cleanly ===\n"), "{stdout}");

    let test_out = crate::driver::compile_with_mode(&path, &read, &[], true);
    let test_c = test_out.c_code.as_ref().unwrap_or_else(|| panic!("{}", test_out.render_diagnostics(false)));
    let (tok, terr) = clang_strict_with_includes(test_c, "showcase-test", &test_out.package_roots);
    assert!(tok, "clang rejected showcase test C:\n{terr}\n{test_c}");
    let test_stdout = build_and_run(&test_out, "showcase-test-run");
    assert!(test_stdout.contains("test result: ok. 4 passed; 0 failed; 4 total"), "{test_stdout}");
}

#[test]
fn every_example_is_a_vmm_project_that_builds() {
    use crate::vmm::{build_project, resolve_project_with_cache};
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let cache_dir = scratch("examples-vmm-cache");
    let mut names: Vec<String> = std::fs::read_dir(&examples)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().join("vmm.toml").is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["basics", "billion_rows", "clib", "ecs", "fractal", "gc", "gpu", "hello", "license_server", "llm_demo", "office_app", "parallel", "py_sdk", "raytracing", "savegame", "self_updating_cli", "showcase", "systems", "todo", "triangle", "ui_demo", "ui_docs", "web_hello"]);
    for name in &names {
        let proj = resolve_project_with_cache(&examples.join(name), false, &cache_dir).unwrap();
        let art = build_project(&proj, false, false).unwrap_or_else(|e| panic!("{name}: {e}"));
        if crate::vmm::is_library(&proj) {
            assert!(art.exe_file.is_file(), "{name}: {}", art.exe_file.display());
            if name == "clib" {
                assert!(art.exe_file.with_file_name("geom.h").is_file(), "{name}: missing geom.h");
            } else if name == "py_sdk" {
                assert!(art.exe_file.with_file_name("py_sdk.py").is_file(), "{name}: missing py_sdk.py");
                if let Ok(py_run) = Command::new("python3").arg(examples.join(name).join("test_sdk.py")).output() {
                    assert!(
                        py_run.status.success(),
                        "{name} python3 test failed: {}",
                        String::from_utf8_lossy(&py_run.stderr)
                    );
                }
            }
            let tests = build_project(&proj, false, true).unwrap_or_else(|e| panic!("{name} tests: {e}"));
            let test_run = Command::new(&tests.exe_file).output().unwrap();
            assert!(test_run.status.success(), "{name} tests: {}", String::from_utf8_lossy(&test_run.stdout));
            continue;
        }
        if name == "billion_rows" {
            // 1BRC: needs an input file; check it against the official 1brc samples it ships.
            let samples = examples.join(name).join("samples");
            for sample in ["10", "boundaries", "complex-utf8"] {
                let input = samples.join(format!("measurements-{sample}.txt"));
                let run = Command::new(&art.exe_file).arg(&input).output().unwrap();
                assert!(run.status.success(), "{name} {sample}: {}", String::from_utf8_lossy(&run.stderr));
                let expected = std::fs::read_to_string(input.with_extension("out")).unwrap();
                assert_eq!(String::from_utf8_lossy(&run.stdout), expected, "{name} {sample}");
            }
        } else if name == "fractal" {
            // Requires a GPU compute runtime (OpenCL/CUDA with FP64) and writes two 8K PNGs;
            // verify the binary builds cleanly without executing it on headless CI runners.
            assert!(art.exe_file.is_file(), "{name}: {}", art.exe_file.display());
        } else {
            let mut cmd = Command::new(&art.exe_file);
            if name == "ecs" || name == "triangle" || name == "raytracing" || name == "ui_demo" || name == "ui_docs" || name == "office_app" {
                cmd.env("VEX_HEADLESS", "1");
            }
            let run = cmd.output().unwrap();
            assert!(run.status.success(), "{name}: {}", String::from_utf8_lossy(&run.stderr));
            if name == "hello" {
                assert_eq!(String::from_utf8_lossy(&run.stdout), "Hello from Vex!\n");
            }
        }
        let tests = build_project(&proj, false, true).unwrap_or_else(|e| panic!("{name} tests: {e}"));
        let test_run = Command::new(&tests.exe_file).output().unwrap();
        assert!(test_run.status.success(), "{name} tests: {}", String::from_utf8_lossy(&test_run.stdout));
    }
}

#[test]
fn immutable_locals_and_pointers_emit_const() {
    let c = c_of(
        "module m;
         struct P { int x; }
         void f(P* p, mut P* q) { q.x = p.x; }
         int main() { int a = 1; mut int b = 2; b = a; P v = P { x: 1 }; mut P w = P {}; f(&v, &mut w); return w.x; }",
    );
    assert!(c.contains("const int32_t a = 1;"));
    assert!(c.contains("int32_t b = 2;"));
    assert!(c.contains("static void m_f(const m_P* const p, m_P* q)"));
    assert!(c.contains("q->x = p->x;"));
    assert!(c.contains("m_P w = {};"));
    assert!(clang_strict(&c, "const").0);
}

#[test]
fn defer_runs_in_reverse_at_block_exit_and_before_return() {
    let src = "module m;
        @c_import(\"stdio.h\") as c;
        int work(int n) {
            defer c.printf(\"cleanup %d\\n\", n);
            mut int i = 0;
            while (i < 3) {
                defer c.printf(\"iter %d\\n\", i);
                i += 1;
                if (i == 2) { continue; }
                if (i == 3) { break; }
            }
            {
                defer c.printf(\"inner\\n\");
                c.printf(\"first\\n\");
            }
            if (n > 0) { return n * 2; }
            return 0;
        }
        int main() { defer c.printf(\"a\\n\"); defer c.printf(\"b\\n\"); c.printf(\"%d\\n\", work(5)); return 0; }";
    let out = compile_str("defer.vx", src);
    assert!(out.c_code.is_some(), "{}", out.render_diagnostics(false));
    assert!(clang_strict(out.c_code.as_ref().unwrap(), "defer").0);
    let stdout = build_and_run(&out, "defer-run");
    assert_eq!(stdout, "iter 1\niter 2\niter 3\nfirst\ninner\ncleanup 5\n10\nb\na\n");
}

#[test]
fn nullable_unwrap_and_coalesce() {
    let src = "module m;
        @c_import(\"stdio.h\") as c;
        struct N { int v; N? next; }
        int sum(N? head) {
            mut int total = 0;
            N? mut cur = head;
            while (cur != null) {
                if (N* n = cur) { total += n.v; cur = n.next; }
            }
            return total;
        }
        int main() {
            N c3 = N { v: 3 };
            N b = N { v: 2, next: &c3 };
            N a = N { v: 1, next: &b };
            N? none = null;
            N* fb = none ?? &a;
            c.printf(\"%d %d\\n\", sum(&a), fb.v);
            return 0;
        }";
    let out = compile_str("null.vx", src);
    assert!(out.c_code.is_some(), "{}", out.render_diagnostics(false));
    assert_eq!(build_and_run(&out, "null-run"), "6 1\n");
}

#[test]
fn c_import_maps_structs_functions_and_enums() {
    let dir = scratch("cimport");
    std::fs::write(dir.join("lib.h"), "typedef struct { int r, g; } Color;\nenum { KEY_A = 65 };\nstatic inline int mix(Color c) { return c.r + c.g; }\n").unwrap();
    let main = dir.join("main.vx");
    std::fs::write(&main, "module app;\n@c_import(\"lib.h\") as lib;\nint main() { lib.Color col = lib.Color { r: 1, g: lib.KEY_A }; return lib.mix(col) - 66; }\n").unwrap();
    let out = compile(&main, &|p| std::fs::read_to_string(p).ok(), &[]);
    let c = out.c_code.unwrap_or_else(|| panic!("{}", out.diags.render(&out.sources, false)));
    assert!(c.contains("#include \"lib.h\""));
    assert!(c.contains("const Color col = { .r = 1, .g = KEY_A };"));
    assert!(c.contains("return mix(col) - 66;"));
}

#[test]
fn vex_functions_pass_as_c_function_pointers() {
    let dir = scratch("cimport-fnptr");
    std::fs::write(
        dir.join("cb.h"),
        "typedef void (*cb_t)(void*);\n\
         static inline void call_raw(void (*f)(void*), void* arg) { f(arg); }\n\
         static inline void call_td(cb_t f, void* arg) { f(arg); }\n",
    )
    .unwrap();
    let main = dir.join("main.vx");
    std::fs::write(
        &main,
        "module app;\n@c_import(\"cb.h\") as cb;\n\
         void ro(void* arg) { }\n\
         void rw(mut void* arg) { mut int* p = arg as mut int*; *p += 1; }\n\
         int main() { mut int v = 0; cb.call_raw(ro, &mut v); cb.call_raw(rw, &mut v); cb.call_td(rw, &mut v); return v - 2; }\n",
    )
    .unwrap();
    let out = compile(&main, &|p| std::fs::read_to_string(p).ok(), &[]);
    let c = out.c_code.clone().unwrap_or_else(|| panic!("{}", out.diags.render(&out.sources, false)));
    // A read-only `void*` parameter is `const void*` in C: the function is cast to the C parameter type.
    assert!(c.contains("call_raw((void (*)(void *))(app_ro), &v);"), "{c}");
    assert!(c.contains("call_td((cb_t)(app_rw), &v);"), "{c}");
    let (ok, err) = clang_strict_with_includes(&c, "cimport-fnptr-strict", std::slice::from_ref(&dir));
    assert!(ok, "clang rejected the generated C:\n{err}");
}

#[test]
fn imports_mangle_names_and_enforce_visibility() {
    let dir = scratch("modules");
    std::fs::create_dir_all(dir.join("game")).unwrap();
    std::fs::write(
        dir.join("game/player.vx"),
        "module game.player;\npub struct Player { pub int hp; int secret; }\npub Player spawn() { return Player { hp: 10, secret: 1 }; }\nvoid hidden() {}\n",
    )
    .unwrap();
    let main = dir.join("main.vx");
    let read = |p: &Path| std::fs::read_to_string(p).ok();
    std::fs::write(&main, "module app;\nimport game.player;\nint main() { player.Player p = player.spawn(); return p.hp; }\n").unwrap();
    let ok = compile(&main, &read, &[]);
    let c = ok.c_code.unwrap_or_else(|| panic!("{}", ok.diags.render(&ok.sources, false)));
    assert!(c.contains("const game_player_Player p = game_player_spawn();"));

    // Direct item import (`import game.player.Player;`) and glob import (`import game.player.*;`)
    std::fs::write(&main, "module app;\nimport game.player.Player;\nimport game.player.spawn as make_p;\nint main() { Player p = make_p(); return p.hp; }\n").unwrap();
    assert!(compile(&main, &read, &[]).c_code.is_some());

    std::fs::write(&main, "module app;\nimport game.player.*;\nint main() { Player p = spawn(); return p.hp; }\n").unwrap();
    assert!(compile(&main, &read, &[]).c_code.is_some());

    std::fs::write(&main, "module app;\nimport game.player.hidden;\nint main() { return 0; }\n").unwrap();
    assert_eq!(compile(&main, &read, &[]).diags.list[0].code, "E0603");

    std::fs::write(&main, "module app;\nimport game.player;\nint main() { player.Player p = player.spawn(); player.hidden(); return p.secret; }\n").unwrap();
    let bad = compile(&main, &read, &[]);
    let codes: Vec<_> = bad.diags.list.iter().map(|d| d.code).collect();
    assert_eq!(codes, vec!["E0603", "E0616"]);

    std::fs::write(&main, "module app;\nimport game.missing;\nint main() { return 0; }\n").unwrap();
    assert_eq!(compile(&main, &read, &[]).diags.list[0].code, "E0583");
}

#[test]
fn error_assign_to_immutable_variable() {
    let src = "module m;\nint main() {\n    int x = 5;\n    x = 6;\n    return x;\n}\n";
    let out = compile_str("imm.vx", src);
    assert!(out.c_code.is_none());
    let text = out.render_diagnostics(false);
    assert!(text.contains("[E0384] Error: cannot assign to immutable variable `x`"), "{text}");
    assert!(text.contains("x = 6;"));
    assert!(text.contains("`x` is declared immutable here"));
    assert!(text.contains("Help: make it mutable: `mut int x`"));
}

#[test]
fn error_return_pointer_to_stack() {
    let src = "module m;\nint* f() {\n    int local = 1;\n    return &local;\n}\nint main() { return 0; }\n";
    let out = compile_str("escape.vx", src);
    let text = out.render_diagnostics(false);
    assert_eq!(out.diags.list.len(), 1, "{text}");
    assert!(text.contains("[E0515] Error: cannot return a pointer to local variable `local`"), "{text}");
    assert!(text.contains("return &local;"));
    assert!(text.contains("`local` is declared here and dies when the function returns"));
}

#[test]
fn error_stack_escape_through_struct_and_variables() {
    assert_eq!(codes("module m; struct S { int* p; } S make() { int x = 1; return S { p: &x }; } int main() { return 0; }"), vec!["E0515"]);
    assert_eq!(codes("module m; int* f() { int x = 1; int* p = &x; return p; } int main() { return 0; }"), vec!["E0515"]);
    assert_eq!(codes("module m; struct H { int* p; } void f(mut H* h) { int x = 1; h.p = &x; } int main() { return 0; }"), vec!["E0597"]);
    assert_eq!(codes("module m; int? mut g = null; void f() { int x = 1; g = &x; } int main() { return 0; }"), vec!["E0597"]);
    assert_eq!(codes("module m; int main() { int? mut p = null; { int inner = 1; p = &inner; } return 0; }"), vec!["E0597"]);
    assert!(codes("module m; int main() { int outer = 1; int? mut p = null; { p = &outer; } return 0; }").is_empty());
    assert!(codes("module m; int* id(int* p) { return p; } int main() { return 0; }").is_empty());
}

#[test]
fn wide_literal_arithmetic_and_shifts_use_the_wide_type() {
    let src = "module m;
        @c_import(\"stdio.h\") as c;
        i64 g = 1 << 40;
        i64 shl(int n) { return 1 << n; }
        u64 mask(u32 bits) { return (1 << bits) - 1; }
        int main() {
            i64 a = 1 << 40;
            u64 b = 1 << 63;
            i64 d = 3000000 * 3000000;
            u32 e = 1 << 31;
            int k = 3;
            var small = 1 << k;
            bool good = a == g && shl(40) == a && mask(40) == 1099511627775 && b == 9223372036854775808
                && d == 9000000000000 && e == 2147483648 && small == 8;
            if (good) { _ = c.printf(\"ok\\n\"); }
            return 0;
        }";
    let c = c_of(src);
    assert!(c.contains("(int64_t)1 << 40"), "{c}");
    assert!(c.contains("(int64_t)3000000 * (int64_t)3000000"), "{c}");
    assert!(c.contains("(uint32_t)1 << 31"), "{c}");
    let (ok, err) = clang_strict(&c, "wide-literals");
    assert!(ok, "clang rejected the generated C:\n{err}");
    let out = compile_str("test.vx", src);
    assert_eq!(build_and_run(&out, "wide-literals-run"), "ok\n");
}

#[test]
fn integer_division_overflow_and_shifts_are_defined() {
    let src = r#"module m;

struct S { int v; }

int div(int a, int b) { return a / b; }
int rem(int a, int b) { return a % b; }
u32 shl(u32 x, int n) { return x << n; }
u8 shr8(u8 x, int n) { return x >> n; }
i64 sar(i64 x, u8 n) { return x >> n; }

test "wrapping, masked shifts and checked division" {
    int max = 2147483647;
    mut int w = max;
    w += 1;
    assert_eq(w, -2147483647 - 1);
    assert_eq(rem(w, -1), 0);
    assert_eq(div(-7, 2), -3);
    assert_eq(rem(-7, 2), -1);
    assert_eq(shl(1, 33), 2);
    assert_eq(shl(1, -1), 2147483648);
    assert_eq(sar(-8, 65), -4);
    assert_eq(shr8(200, 8), 0);
    assert_eq(shr8(200, 33), 100);
    mut int[2] arr = [9, 10];
    mut S s = S { v: 9 };
    int three = 3;
    arr[1] /= three;
    s.v %= three;
    mut u64 y = 1;
    y <<= three + 61;
    assert_eq(arr[1], 3);
    assert_eq(s.v, 0);
    assert_eq(y, 1);
}

test "float to integer casts saturate" {
    f64 big = 1e30;
    f64 nan = 0.0 / 0.0;
    f32 neg = -5.5;
    assert_eq(big as int, 2147483647);
    assert_eq(-big as i64, -9223372036854775807 - 1);
    assert_eq(nan as int, 0);
    assert_eq(neg as u8, 0);
    assert_eq(neg as i8, -5);
    assert_eq(big as u64, 18446744073709551615);
    assert_eq(255.9 as u8, 255);
}

test "division by zero" should_panic("integer division by zero") {
    _ = div(1, 0);
}

test "remainder by zero" should_panic("integer division by zero") {
    mut int x = 5;
    int zero = 0;
    x %= zero;
}

test "division overflow" should_panic("integer division overflow") {
    _ = div(-2147483647 - 1, -1);
}
"#;
    let out = compile_test_str("m.vx", src);
    let c = out.c_code.as_ref().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    assert!(c.contains("vx_div_i32(a, b)") && c.contains("x << (n & 31)") && c.contains("arr.data[vx_bounds_check(1, 2, \"array index out of bounds\")], three)"), "{c}");
    let (ok, err) = clang_strict(c, "int-defined");
    assert!(ok, "clang rejected the generated C:\n{err}");
    let stdout = build_and_run(&out, "int-defined-run");
    assert!(stdout.contains("5 passed; 0 failed"), "{stdout}");
    // Literal divisors that can neither be zero nor -1 need no check.
    let c = c_of("module m; int f(int a) { return a / 4 + a % 3; } int main() { return f(5); }");
    assert!(c.contains("a / 4 + a % 3"), "{c}");
}

#[test]
fn zero_values_must_not_hold_null_non_null_pointers() {
    let decls = "module m;
        interface Shape { f32 area(self); }
        struct Holder { int* p; int n; }
        struct Outer { Holder h; }
        struct WithIface { Shape s; }
        struct WithFn { fn(int) -> int f; }
        struct Plain { int a; Holder? h; int*? q; }
        enum U { A { int* p }, B }
        enum V { B, A { int* p } }
        ";
    let cases = [
        ("mut Holder hd;", vec!["E0381"]),
        ("mut Outer o;", vec!["E0381"]),
        ("mut WithIface w;", vec!["E0381"]),
        ("mut WithFn w;", vec!["E0381"]),
        ("mut Holder[2] a;", vec!["E0381"]),
        ("mut int*[2] a;", vec!["E0381"]),
        ("mut U u;", vec!["E0381"]),
        ("Holder h = Holder { n: 1 };", vec!["E0381"]),
        ("Outer o = Outer { h: Holder { n: 1 } };", vec!["E0381"]),
        ("U u = U.A {};", vec!["E0381"]),
        // Zero is valid: nullable pointers, a tagged union whose zero variant has no pointer.
        ("mut Plain p; mut V v; mut int x;", vec![]),
        ("int y = 1; Holder h = Holder { p: &y };", vec![]),
    ];
    for (body, want) in cases {
        let src = format!("{decls} void f() {{ {body} }}");
        assert_eq!(codes(&src), want, "{body}");
    }
    assert_eq!(codes(&format!("{decls} mut Holder G;")), vec!["E0381"]);
    assert_eq!(codes(&format!("{decls} mut Plain G;")), Vec::<&str>::new());
}

#[test]
fn match_payload_bindings_are_invalidated_by_writes_to_the_union() {
    let decls = "module m;
        enum Shape { Circle { f32 r }, Rect { f32 w, f32 h } }
        struct Holder { Shape s; int n; }
        void reset(mut Shape* s) { *s = Shape.Rect { w: 1, h: 1 }; }
        void grow(mut Holder* self) { self.n += 1; }
        ";
    let cases = [
        ("void f() { mut Shape sh = Shape.Circle { r: 1 }; match (&mut sh) { Shape.Circle { r } => { sh = Shape.Rect { w: 1, h: 2 }; *r = 2.0; }, else => {}, } }", vec!["E0595"]),
        ("void f(mut Shape* p) { match (p) { Shape.Circle { r } => { reset(p); *r = 3.0; }, else => {}, } }", vec!["E0595"]),
        ("void f(mut Shape* p) { match (p) { Shape.Circle { r } => { *p = Shape.Rect {}; f32 x = *r; _ = x; }, else => {}, } }", vec!["E0595"]),
        ("void f(mut Holder* h) { match (&mut h.s) { Shape.Circle { r } => { var q = r; h.grow(); *q = 1.0; }, else => {}, } }", vec!["E0595"]),
        ("void f(mut Shape* p) { match (p) { Shape.Circle { r } => { for (i in 0..2) { *r = 1.0; reset(p); } }, else => {}, } }", vec!["E0595"]),
        // Writes through the binding, to sibling fields, and after the last use are fine.
        ("void f(mut Holder* h) { match (&mut h.s) { Shape.Circle { r } => { h.n += 1; *r = 1.0; h.s = Shape.Rect {}; }, else => {}, } }", vec![]),
        ("void f(mut Shape* p) { match (p) { Shape.Circle { r } => { *r = 1.0; defer reset(p); *r = 2.0; }, else => {}, } }", vec![]),
        // By-value bindings are copies.
        ("void f() { mut Shape sh = Shape.Circle { r: 1 }; match (sh) { Shape.Circle { r } => { sh = Shape.Rect {}; f32 x = r; _ = x; }, else => {}, } }", vec![]),
    ];
    for (body, want) in cases {
        assert_eq!(codes(&format!("{decls} {body}")), want, "{body}");
    }
}

#[test]
fn escape_summaries_check_call_sites() {
    let decls = "module m;
        int? mut G = null;
        int G2 = 5;
        struct Box { int* p; }
        interface Sink { void take(mut self, int* p); }
        struct Keeper : Sink { int n; }
        void take(mut Keeper* self, int* p) { G = p; }
        struct Dropper : Sink { int n; }
        void take(mut Dropper* self, int* p) { self.n += *p; }
        void keep(int* p) { G = p; }
        void keep2(int* q) { keep(q); }
        void put(mut Box* b, int* v) { b.p = v; }
        int* id(int* p) { return p; }
        void rec(int* p, int n) { if (n > 0) { rec(p, n - 1); } else { keep(p); } }
        void call_fp(fn(int*) -> void f, int* p) { f(p); }
        void sink(mut Sink s, int* p) { s.take(p); }
        ";
    let cases = [
        // Escapes through a callee, directly, transitively, recursively, via an interface or a function pointer.
        ("void f() { int x = 1; keep(&x); }", vec!["E0597"]),
        ("void f() { int x = 1; keep2(&x); }", vec!["E0597"]),
        ("void f() { int x = 1; rec(&x, 3); }", vec!["E0597"]),
        ("void f() { mut Keeper k = Keeper {}; int x = 1; sink(&mut k, &x); }", vec!["E0597"]),
        ("void f() { fn(int*) -> void g = keep; int x = 1; call_fp(g, &x); }", vec!["E0597"]),
        // Flows into another argument: fine when that argument does not outlive the data.
        ("void f(mut Box* out) { int x = 1; put(out, &x); }", vec!["E0597"]),
        ("void f() { mut Box b = Box { p: &G2 }; { int inner = 3; put(&mut b, &inner); } }", vec!["E0597"]),
        ("void f() { int x = 1; mut Box b = Box { p: &x }; int y = 2; put(&mut b, &y); }", vec![]),
        // Returned parameters keep the argument's origin.
        ("int* f() { int x = 1; return id(&x); }", vec!["E0515"]),
        ("int* f() { return id(&G2); }", vec![]),
        ("void f() { keep(&G2); int x = 1; _ = id(&x); }", vec![]),
        // Branch merging: either branch's pointer may be in `p` afterwards.
        ("int* f(bool c) { int x = 1; int* mut p = &G2; if (c) { p = &x; } else { p = &G2; } return p; }", vec!["E0515"]),
        ("int* f(bool c) { int x = 1; int* mut p = &G2; if (c) { p = &x; return &G2; } return p; }", vec![]),
        ("int* f(int n) { int x = 1; int* mut p = &G2; while (n > 0) { p = &x; break; } return p; }", vec!["E0515"]),
    ];
    for (body, want) in cases {
        let src = format!("{decls} {body}");
        assert_eq!(codes(&src), want, "{body}");
    }
    // The error names the chain from the call to the store.
    let out = compile_str("m.vx", &format!("{decls} void f() {{ int x = 1; keep2(&x); }}"));
    let d = out.diags.list.iter().find(|d| d.code == "E0597").expect("E0597");
    assert!(d.primary_label.contains("passed to `keep2`"), "{}", d.primary_label);
    let labels: Vec<&str> = d.secondary.iter().map(|(_, l)| l.as_str()).collect();
    assert!(labels.contains(&"passed to `keep`") && labels.contains(&"stored into `G`"), "{labels:?}");

    // Heap objects built and returned keep their parameters (`returned`, not escapes); `with` restores.
    let ok_src = "module m;
        import std.mem;
        import std.mem.Allocator;
        struct St { mut Allocator alloc; }
        mut St* mk(mut Allocator alloc) { mut St* s = mem.create<St>(alloc).expect(\"oom\"); *s = St { alloc: alloc }; return s; }
        context { int*? last = null; }
        void scoped(int* p) { with ctx.last = p; }
        void f() { int x = 1; scoped(&x); }
        ";
    let out = compile_with_std("m.vx", ok_src);
    assert!(out.diags.list.iter().all(|d| !d.code.starts_with('E')), "{}", out.render_diagnostics(false));

    // The summary text shown by hover and `vex docs`.
    let text = decls.to_string();
    let read = move |p: &Path| (p == Path::new("m.vx")).then(|| text.clone());
    let sums = crate::driver::doc_summaries(Path::new(""), &["m".to_string()], &read, &crate::driver::CompileConfig { no_std: true, ..Default::default() });
    assert_eq!(sums.get("m:keep"), Some(&vec!["`p` escapes (stored into `G`)".to_string()]), "{sums:?}");
    assert_eq!(sums.get("m:put"), Some(&vec!["`v` is stored behind `b`".to_string()]), "{sums:?}");
    assert_eq!(sums.get("m:id"), Some(&vec!["`p` may be returned".to_string()]), "{sums:?}");
    assert_eq!(sums.get("m:Keeper.take"), Some(&vec!["`p` escapes (stored into `G`)".to_string()]), "{sums:?}");
    assert!(!sums.contains_key("m:Dropper.take"), "{sums:?}");
}

#[test]
fn noescape_and_escapes_pin_summaries() {
    let decls = "module m;
        int? mut G = null;
        int G2 = 5;
        void keep(int* p) { G = p; }
        @noescape(\"q\") void half(int* p, int* q) { G = p; }
        @escapes(\"p\") void later(int* p) {}
        @noescape void peek(int* p, int* q) { _ = *p + *q; }
        ";
    let cases = [
        // A pinned parameter that escapes, directly or through a callee.
        ("@noescape void f(int* p) { G = p; }", vec!["E0590"]),
        ("@noescape(\"p\") void f(int* p) { keep(p); }", vec!["E0590"]),
        ("void f() { int x = 1; half(&x, &x); }", vec!["E0597"]),
        ("void f() { int y = 2; half(&G2, &y); }", vec![]),
        // `@escapes` binds callers even though the body stores nothing.
        ("void f() { int x = 1; later(&x); }", vec!["E0597"]),
        ("void f() { int x = 1; int y = 2; peek(&x, &y); }", vec![]),
        // Invalid uses.
        ("@noescape(\"nope\") void g(int* p) {}", vec!["E0840"]),
        ("@noescape(1) void g(int* p) {}", vec!["E0061"]),
        ("@noescape(\"p\") @escapes(\"p\") void g(int* p) {}", vec!["E0840"]),
    ];
    for (body, want) in cases {
        assert_eq!(codes(&format!("{decls} {body}")), want, "{body}");
    }
    let out = compile_str("m.vx", &format!("{decls} void f() {{ int x = 1; later(&x); }}"));
    let d = out.diags.list.iter().find(|d| d.code == "E0597").expect("E0597");
    assert!(d.secondary.iter().any(|(_, l)| l == "declared `@escapes`"), "{:?}", d.secondary);
}

#[test]
fn consumes_rejects_straight_line_use_after_free() {
    let decls = "module m;
        import std.mem;
        struct P { int v; }
        @consumes(\"p\") void drop_it(mut P* p, int tag) { mem.destroy(ctx.allocator, p); }
        ";
    let errors = |body: &str| -> Vec<&'static str> {
        let out = compile_with_std("m.vx", &format!("{decls} {body}"));
        out.diags.list.iter().filter(|d| d.code.starts_with('E')).map(|d| d.code).collect()
    };
    let new = "mut P* h = mem.create<P>(ctx.allocator).unwrap();";
    let cases = [
        (format!("void f() {{ {new} mem.destroy(ctx.allocator, h); h.v = 3; }}"), vec!["E0589"]),
        (format!("void f() {{ {new} mut P* a = h; mem.destroy(ctx.allocator, h); mem.destroy(ctx.allocator, a); }}"), vec!["E0589"]),
        (format!("void f() {{ {new} drop_it(h, 1); if (true) {{ h.v = 1; }} }}"), vec!["E0589"]),
        ("void f() { mut u8[] b = mem.alloc_slice<u8>(ctx.allocator, 4).unwrap(); mem.free_slice(ctx.allocator, b); b[0] = 1; }".to_string(), vec!["E0589"]),
        // A free in a branch, a deferred free, and a new value are fine.
        (format!("void f(bool c) {{ {new} if (c) {{ mem.destroy(ctx.allocator, h); }} h.v = 1; }}"), vec![]),
        (format!("void f() {{ {new} defer mem.destroy(ctx.allocator, h); h.v = 2; }}"), vec![]),
        (format!("void f() {{ {new} mem.destroy(ctx.allocator, h); h = mem.create<P>(ctx.allocator).unwrap(); h.v = 4; mem.destroy(ctx.allocator, h); }}"), vec![]),
        // Invalid uses of the attribute.
        ("@consumes(\"nope\") void g(int* p) {}".to_string(), vec!["E0840"]),
        ("@consumes void g(int n) {}".to_string(), vec!["E0840"]),
        ("@consumes(1) void g(int* p) {}".to_string(), vec!["E0061"]),
    ];
    for (body, want) in cases {
        assert_eq!(errors(&body), want, "{body}");
    }
}

#[test]
fn helpers_used_only_by_uninstantiated_generics_compile_without_warnings() {
    // `helper` is only called from the generic template `wrap<T>`, which nothing instantiates: tree shaking
    // drops it from unity builds; where it is kept (split builds) it is `[[maybe_unused]]`.
    let c = c_of("module m; int helper(int x) { return x + 1; } T wrap<T>(T v) { _ = helper(1); return v; } int main() { return 0; }");
    assert!(!c.contains("m_helper("), "{c}");
    let (ok, err) = clang_strict(&c, "generic-only-helper");
    assert!(ok, "clang rejected the generated C:\n{err}");
    // Once an instance calls it, it is used.
    let used = c_of("module m; int helper(int x) { return x + 1; } T wrap<T>(T v) { _ = helper(1); return v; } int main() { return wrap(0); }");
    assert!(used.contains("static int32_t m_helper(") && !used.contains("[[maybe_unused]] static int32_t m_helper("), "{used}");
}

#[test]
fn for_over_array_by_value_copies_elements() {
    // A by-value element of a local array is a copy: storing it in an outer array is fine.
    let ok = "module m; struct D { u8[4] bytes; }
        int main() {
            mut u8[4] k = [];
            if (k[0] == 0) { D d = D { bytes: [1, 2, 3, 4] }; for (i, b in d.bytes) { k[i] = b; } }
            if (k[0] == 1) { u8[4] arr = [5, 6, 7, 8]; for (b in arr) { k[0] = b; } }
            return k[0] as int;
        }";
    assert!(codes(ok).is_empty(), "{:?}", codes(ok));
    // Elements that are pointers to locals still carry their origin, and `mut p*` points into the array.
    assert_eq!(codes("module m; int* f() { int a = 1; int*[1] ps = [&a]; for (p in ps) { return p; } return ps[0]; } int main() { return 0; }"), vec!["E0515", "E0515"]);
    assert_eq!(codes("module m; int* f() { mut int[2] xs = [1, 2]; for (mut p* in xs) { return p; } return &xs[0]; } int main() { return 0; }"), vec!["E0515", "E0515"]);
}

#[test]
fn error_mutation_through_read_only_pointer() {
    assert_eq!(codes("module m; struct P { int x; } void f(P* p) { p.x = 1; } int main() { return 0; }"), vec!["E0594"]);
    assert_eq!(codes("module m; void f(int* p) { *p = 1; } int main() { return 0; }"), vec!["E0594"]);
    assert_eq!(codes("module m; int main() { int x = 1; mut int* p = &mut x; return 0; }"), vec!["E0596"]);
    assert_eq!(codes("module m; void set(mut int* p) { *p = 1; } int main() { mut int x = 0; set(&x); return x; }"), vec!["E0308"]);
}

#[test]
fn error_mutating_method_on_immutable_receiver() {
    let base = "module m; struct C { int n; } void inc(mut C* self) { self.n += 1; }";
    assert_eq!(codes(&format!("{base} int main() {{ C c = C {{}}; c.inc(); return 0; }}")), vec!["E0596"]);
    assert_eq!(codes(&format!("{base} void f(C* c) {{ c.inc(); }} int main() {{ return 0; }}")), vec!["E0594"]);
    assert!(codes(&format!("{base} int main() {{ mut C c = C {{}}; c.inc(); return c.n; }}")).is_empty());
}

#[test]
fn error_nullable_dereference() {
    assert_eq!(codes("module m; struct N { int v; } int f(N? n) { return n.v; } int main() { return 0; }"), vec!["E0801"]);
    assert_eq!(codes("module m; int f(int? n) { return *n; } int main() { return 0; }"), vec!["E0801"]);
    assert_eq!(codes("module m; int main() { int* p = null; return 0; }"), vec!["E0308"]);
    assert!(codes("module m; int f(int? n) { if (int* p = n) { return *p; } return 0; } int main() { return 0; }").is_empty());
}

#[test]
fn error_type_and_name_resolution() {
    assert_eq!(codes("module m; int main() { int x = true; return 0; }"), vec!["E0308"]);
    assert_eq!(codes("module m; int main() { return y; }"), vec!["E0425"]);
    assert_eq!(codes("module m; int f() { } int main() { return 0; }"), vec!["E0318"]);
    assert_eq!(codes("module m; void f(int a) {} int main() { f(1, 2); return 0; }"), vec!["E0061"]);
    assert_eq!(codes("module m; struct S { int a; } int main() { S s = S { b: 1 }; return 0; }"), vec!["E0560"]);
    assert_eq!(codes("module m; int main() { int x; return 0; }"), vec!["E0381"]);
    assert_eq!(codes("module m; struct A { A a; } int main() { return 0; }"), vec!["E0072"]);
    assert_eq!(codes("module m; int main() { break; }"), vec!["E0268"]);
    assert_eq!(codes("module m; int main() { int x = 1; int x = 2; return 0; }"), vec!["E0128"]);
}

#[test]
fn error_parse_diagnostics() {
    assert_eq!(codes("int main() { return 0; }"), vec!["E0202"]);
    let out = compile_str("p.vx", "module m;\nint main() {\n    int x = 1\n    return x;\n}\n");
    let text = out.render_diagnostics(false);
    assert!(text.contains("[E0201] Error: expected `;`, found `return`"), "{text}");
    assert!(text.contains("add `;` here"));
}

#[test]
fn enums_tagged_unions_and_exhaustive_match() {
    let src = "module m;
        @c_import(\"stdio.h\") as c;
        pub enum Color { Red, Green = 10, Blue }
        pub enum Shape {
            Circle { f32 r },
            Rect { f32 w, f32 h },
            Point,
        }
        int area10(Shape s) {
            match (s) {
                Shape.Circle { r } => return (r * r * 3.0) as int,
                Shape.Rect { w, h } => return (w * h * 10.0) as int,
                Shape.Point => return 0,
            }
        }
        void scale_shape(mut Shape* s, f32 k) {
            match (s) {
                Shape.Circle { r } => { *r *= k; }
                Shape.Rect { w, h } => { *w *= k; *h *= k; }
                else => {}
            }
        }
        int main() {
            Color col = Color.Blue;
            mut int code = 0;
            if (col == Color.Blue) {
                match (col) {
                    Color.Red => code = 1,
                    Color.Green => code = 10,
                    Color.Blue => code = col as int,
                }
            }
            mut Shape sh = Shape.Rect { w: 2.0, h: 3.5 };
            scale_shape(&mut sh, 2.0);
            Shape pt = Shape.Point;
            c.printf(\"%d %d %d\\n\", code, area10(sh), area10(pt));
            return 0;
        }";
    let out = compile_str("enums.vx", src);
    let c = out.c_code.as_ref().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    let (ok, err) = clang_strict(c, "enums");
    assert!(ok, "clang rejected enums C:\n{err}\n{c}");
    assert_eq!(build_and_run(&out, "enums-run"), "11 280 0\n");

    // Non-exhaustive match and duplicate match arm errors
    assert_eq!(
        codes("module m; enum C { A, B } int f(C c) { match (c) { C.A => return 1, } return 0; } int main() { return 0; }"),
        vec!["E0810"]
    );
    assert_eq!(
        codes("module m; enum C { A, B } int f(C c) { match (c) { C.A => return 1, C.A => return 2, C.B => return 3 } } int main() { return 0; }"),
        vec!["E0811"]
    );
    assert_eq!(
        codes("module m; int f(int x) { match (x) { 1 => return 1, 2 => return 2 } } int main() { return 0; }"),
        vec!["E0810"]
    );
}

#[test]
fn fixed_arrays_slices_and_for_loops() {
    let src = "module m;
        @c_import(\"stdio.h\") as c;
        int sum_slice(int[] s) {
            mut int total = 0;
            for (x in s) {
                total += x;
            }
            return total;
        }
        void double_slice(mut int[] s) {
            for (i, mut p* in s) {
                *p = *p * 2 + (i as int);
            }
        }
        int main() {
            mut int[4] arr = [10, 20, 30, 40];
            arr[0] = 5;
            int[] view = arr;
            int s1 = sum_slice(view);
            int[] sub = arr[1..3];
            int s2 = sum_slice(sub);
            mut int[] msub = arr[0..4];
            double_slice(msub);
            mut int range_sum = 0;
            for (i in 0..5) {
                defer range_sum += 1;
                if (i == 2) { continue; }
                range_sum += i * 10;
            }
            mut int c_sum = 0;
            for (mut int k = 1; k <= 3; k += 1) {
                c_sum += k;
            }
            c.printf(\"%d %d %d %d %d %zu\\n\", s1, s2, sum_slice(arr), range_sum, c_sum, arr.len);
            return 0;
        }";
    let out = compile_str("arrays.vx", src);
    let c = out.c_code.as_ref().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    let (ok, err) = clang_strict(c, "arrays");
    assert!(ok, "clang rejected arrays C:\n{err}\n{c}");
    assert_eq!(build_and_run(&out, "arrays-run"), "95 50 196 85 6 4\n");

    // Escape analysis on slices of stack arrays & mutability checks
    assert_eq!(
        codes("module m; int[] bad() { int[3] a = [1, 2, 3]; return a; } int main() { return 0; }"),
        vec!["E0515"]
    );
    assert_eq!(
        codes("module m; int[] bad() { int[3] a = [1, 2, 3]; return a[0..2]; } int main() { return 0; }"),
        vec!["E0515"]
    );
    assert_eq!(
        codes("module m; int main() { int[] mut outer = [1, 2]; { int[2] inner = [3, 4]; outer = inner[0..2]; } return 0; }"),
        vec!["E0597"]
    );
    assert_eq!(
        codes("module m; void f(int[] s) { s[0] = 1; } int main() { return 0; }"),
        vec!["E0594"]
    );
    assert_eq!(
        codes("module m; int main() { int[3] a = [1, 2, 3]; a[0] = 9; return 0; }"),
        vec!["E0384"]
    );
    assert_eq!(
        codes("module m; int main() { int[3] a = [1, 2, 3]; mut int[] s = a[0..2]; return 0; }"),
        vec!["E0596"]
    );
    assert_eq!(
        codes("module m; int main() { int[3] a = [1, 2, 3]; return a[3]; }"),
        vec!["E0820"]
    );
}

#[test]
fn unit_testing_and_assertions() {
    let src = "module math;
        @c_import(\"stdio.h\") as c;
        int add(int a, int b) { return a + b; }
        test \"addition works\" {
            mut int cleanup = 0;
            defer c.printf(\"defer_ran=%d\\n\", cleanup);
            cleanup = 42;
            assert(add(2, 3) == 5);
            assert_eq(add(10, -4), 6);
            assert_eq(\"vex\", \"vex\");
        }
        test \"early failure still runs defer\" {
            defer c.printf(\"cleanup_on_fail\\n\");
            assert_eq(1, 1);
        }
        int main() {
            c.printf(\"normal_main\\n\");
            return 0;
        }";
    // Normal build strips test blocks and runs `main`
    let normal = compile_str("math.vx", src);
    let normal_c = normal.c_code.as_ref().unwrap_or_else(|| panic!("{}", normal.render_diagnostics(false)));
    assert!(!normal_c.contains("_vx_test_0_math"));
    assert!(clang_strict(normal_c, "test-normal").0);
    assert_eq!(build_and_run(&normal, "test-normal-run"), "normal_main\n");

    // Test mode compiles test blocks and generates test runner main
    let test_out = compile_test_str("math.vx", src);
    let test_c = test_out.c_code.as_ref().unwrap_or_else(|| panic!("{}", test_out.render_diagnostics(false)));
    let (ok, err) = clang_strict(test_c, "test-runner");
    assert!(ok, "clang rejected test runner C:\n{err}\n{test_c}");
    let stdout = build_and_run(&test_out, "test-runner-run");
    assert!(stdout.contains("test math :: addition works ... defer_ran=42\nok"), "{stdout}");
    assert!(stdout.contains("test math :: early failure still runs defer ... cleanup_on_fail\nok"), "{stdout}");
    assert!(stdout.contains("test result: ok. 2 passed; 0 failed; 2 total"), "{stdout}");

    // Type errors inside test blocks are caught even in normal compile mode
    assert_eq!(
        codes("module m; test \"bad\" { int x = true; assert(1); } int main() { return 0; }"),
        vec!["E0308", "E0308"]
    );
}

#[test]
fn arena_allocator_and_lifetime_analysis() {
    let src = "module m;
        @c_import(\"stdio.h\") as c;
        struct Node { int val; }
        string build_label(mut Arena* a, int id) {
            mut Node* n = a.alloc<Node>();
            n.val = id * 10;
            return string.format(a, \"node#%d=%d\", id, n.val);
        }
        int main() {
            mut Arena frame = Arena.create(4096);
            defer frame.destroy();
            mut int[] buf = frame.alloc_slice<int>(4);
            for (i in 0..4) {
                buf[i] = (i as int) + 1;
            }
            string lbl = build_label(&mut frame, buf[2]);
            c.printf(\"%.*s len=%zu used=%zu\\n\", lbl.len as int, lbl.ptr, buf.len, frame.len);
            frame.reset();
            c.printf(\"after_reset=%zu\\n\", frame.len);
            return 0;
        }";
    let out = compile_str("arena.vx", src);
    let c = out.c_code.as_ref().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    let (ok, err) = clang_strict(c, "arena");
    assert!(ok, "clang rejected arena C:\n{err}\n{c}");
    assert_eq!(build_and_run(&out, "arena-run"), "node#3=30 len=4 used=30\nafter_reset=0\n");

    // Arena escape analysis: returning from local arena (E0598), storing into outer scope (E0598), use after reset (E0591)
    assert_eq!(
        codes("module m; int* bad() { mut Arena a = Arena.create(64); return a.alloc<int>(); } int main() { return 0; }"),
        vec!["E0598"]
    );
    assert_eq!(
        codes("module m; string bad() { mut Arena a = Arena.create(64); return string.format(&mut a, \"hi %d\", 1); } int main() { return 0; }"),
        vec!["E0598"]
    );
    assert_eq!(
        codes("module m; int main() { int? mut outer = null; { mut Arena a = Arena.create(64); outer = a.alloc<int>(); } return 0; }"),
        vec!["E0598"]
    );
    assert_eq!(
        codes("module m; int main() { mut Arena a = Arena.create(64); mut int* p = a.alloc<int>(); a.reset(); *p = 5; return 0; }"),
        vec!["E0591"]
    );
    assert_eq!(
        codes("module m; int main() { Arena a = Arena.create(64); _ = a.alloc<int>(); return 0; }"),
        vec!["E0596"]
    );
}

#[test]
fn generational_pools_handles_and_invalidation() {
    let src = "module m;
        import std.collections.pool;
        import std.collections.pool.Pool;
        import std.collections.pool.Handle;
        struct Enemy { int hp; Handle<Enemy> target; }
        test \"generational pool spawn despawn reuse\" {
            mut Pool<Enemy> p = pool.with_capacity<Enemy>(ctx.allocator, 2).unwrap();
            defer p.destroy();
            Handle<Enemy> h1 = p.spawn(Enemy { hp: 100 }).unwrap();
            Handle<Enemy> h2 = p.spawn(Enemy { hp: 200, target: h1 }).unwrap();
            assert_eq(p.len(), 2 as u32);
            if (mut Enemy* e1 = p.get_mut(h1)) {
                e1.hp -= 30;
            }
            if (Enemy* e1 = p.get(h1)) {
                assert_eq(e1.hp, 70);
            }
            bool d1 = p.despawn(h1);
            assert(d1);
            bool d2 = p.despawn(h1);
            assert(!d2);
            // Stale handle returns null!
            assert(p.get(h1) == null);
            // Slot 0 is reused with bumped generation
            Handle<Enemy> h3 = p.spawn(Enemy { hp: 500 }).unwrap();
            assert_eq(h3.index, h1.index);
            assert(h3 != h1);
            assert(p.get(h1) == null);
            if (Enemy* e3 = p.get(h3)) {
                assert_eq(e3.hp, 500);
            }
            if (Enemy* e2 = p.get(h2)) {
                assert_eq(e2.target, h1);
            }
        }
        int main() { return 0; }";
    let entry = Path::new("pool.vx");
    let read = |p: &Path| {
        if p == entry { Some(src.to_string()) } else { std::fs::read_to_string(p).ok() }
    };
    let test_out = crate::driver::compile_with_mode(entry, &read, &[], true);
    let test_c = test_out.c_code.as_ref().unwrap_or_else(|| panic!("{}", test_out.render_diagnostics(false)));
    let (ok, err) = clang_strict_with_includes(test_c, "pool", &test_out.package_roots);
    assert!(ok, "clang rejected pool C:\n{err}\n{test_c}");
    let stdout = build_and_run(&test_out, "pool-run");
    assert!(stdout.contains("test m :: generational pool spawn despawn reuse ... ok"), "{stdout}");

    let codes_with_std = |code: &str| -> Vec<&'static str> {
        let ep = Path::new("test.vx");
        let r = |p: &Path| if p == ep { Some(code.to_string()) } else { std::fs::read_to_string(p).ok() };
        crate::driver::compile(ep, &r, &[]).diags.list.iter().map(|d| d.code).collect()
    };
    // @borrow safety on std.collections.pool: cannot store, return, or use across pool mutation
    assert_eq!(
        codes_with_std("module m; import std.collections.pool; import std.collections.pool.Pool; import std.collections.pool.Handle; struct E { int hp; } int main() { mut Pool<E> p = pool.create<E>(ctx.allocator); Handle<E> h = p.spawn(E { hp: 1 }).unwrap(); E? ptr = p.get(h); return 0; }"),
        vec!["E0595"]
    );
    assert_eq!(
        codes_with_std("module m; import std.collections.pool.Pool; import std.collections.pool.Handle; struct E { int hp; } E? bad(mut Pool<E>* p, Handle<E> h) { return p.get(h); } int main() { return 0; }"),
        vec!["E0595"]
    );
    assert_eq!(
        codes_with_std("module m; import std.collections.pool; import std.collections.pool.Pool; import std.collections.pool.Handle; struct E { int hp; } int main() { mut Pool<E> p = pool.create<E>(ctx.allocator); Handle<E> h = p.spawn(E { hp: 1 }).unwrap(); if (E* e = p.get(h)) { _ = p.spawn(E { hp: 2 }); int x = e.hp; } return 0; }"),
        vec!["E0595"]
    );
}

#[test]
fn borrow_attribute_and_struct_equality() {
    // User-defined @borrow container + structural == / != on plain structs
    let src = "module m;
        struct Vec2 { f32 x; f32 y; }
        struct Empty {}
        struct Named { string label; Vec2 pos; Empty tag; }
        struct Box { int value; }
        @borrow int? peek(Box* self) { return &self.value; }
        void bump(mut Box* self) { self.value += 1; }
        bool same<T: eq>(T a, T b) { return a == b; }
        test \"plain struct equality and borrow\" {
            Vec2 a = Vec2 { x: 1.0, y: 2.0 };
            Vec2 b = Vec2 { x: 1.0, y: 2.0 };
            Vec2 c = Vec2 { x: 1.0, y: 3.0 };
            assert(a == b);
            assert(a != c);
            assert_eq(a, b);
            assert(same(a, b));
            assert(!same(a, c));
            Named n1 = Named { label: \"hi\", pos: a };
            Named n2 = Named { label: \"hi\", pos: b };
            Named n3 = Named { label: \"bye\", pos: a };
            assert(n1 == n2);
            assert(n1 != n3);
            assert_eq(n1, n2);
            Empty e1 = Empty {};
            Empty e2 = Empty {};
            assert(e1 == e2);
            mut Box bx = Box { value: 10 };
            if (int* p = bx.peek()) {
                assert_eq(*p, 10);
            }
            bx.bump();
            if (int* p = bx.peek()) {
                assert_eq(*p, 11);
            }
        }
        int main() { return 0; }";
    let test_out = compile_test_str("borrow_eq.vx", src);
    let test_c = test_out.c_code.as_ref().unwrap_or_else(|| panic!("{}", test_out.render_diagnostics(false)));
    let (ok, err) = clang_strict(test_c, "borrow_eq");
    assert!(ok, "clang rejected borrow_eq C:\n{err}\n{test_c}");
    let stdout = build_and_run(&test_out, "borrow-eq-run");
    assert!(stdout.contains("test m :: plain struct equality and borrow ... ok"), "{stdout}");

    // @borrow diagnostics on user-defined container
    assert_eq!(
        codes("module m; struct Box { int v; } @borrow int? peek(Box* self) { return &self.v; } int main() { Box b = Box { v: 1 }; int? p = b.peek(); return 0; }"),
        vec!["E0595"]
    );
    assert_eq!(
        codes("module m; struct Box { int v; } @borrow int? peek(Box* self) { return &self.v; } int? leak(Box* b) { return b.peek(); } int main() { return 0; }"),
        vec!["E0595"]
    );
    assert_eq!(
        codes("module m; struct Box { int v; } @borrow int? peek(Box* self) { return &self.v; } void bump(mut Box* self) { self.v += 1; } int main() { mut Box b = Box { v: 1 }; if (int* p = b.peek()) { b.bump(); int x = *p; } return 0; }"),
        vec!["E0595"]
    );
    assert_eq!(
        codes("module m; @borrow struct Bad { int x; } int main() { return 0; }"),
        vec!["E0840"]
    );
    assert_eq!(
        codes("module m; @borrow void bad(int* x) {} int main() { return 0; }"),
        vec!["E0840"]
    );
    // Non-eq struct (contains slice) cannot use == or T: eq; plain struct cannot use <
    assert_eq!(
        codes("module m; struct NonEq { int[] xs; } int main() { NonEq a = NonEq {}; NonEq b = NonEq {}; bool r = a == b; return 0; }"),
        vec!["E0369"]
    );
    assert_eq!(
        codes("module m; struct P { int x; } int main() { P a = P { x: 1 }; P b = P { x: 2 }; bool r = a < b; return 0; }"),
        vec!["E0369"]
    );
}

#[test]
fn vmm_project_scaffold_path_deps_c_config_and_cache() {
    use crate::vmm::{
        DependencySpec, Lockfile, Manifest, add_dependency_with_cache, build_project, check_project,
        clean_project, find_project_root, init_project, new_project, resolve_project_with_cache,
    };

    let ws = scratch("vmm-workspace");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();
    let cache_dir = ws.join("cache");

    // 1. Create a library dependency `vex_math` with `vmm new --lib`, submodules, and a C header
    let math_dir = ws.join("vex_math");
    new_project(&math_dir, true).unwrap();
    assert!(math_dir.join("vmm.toml").is_file());
    assert!(math_dir.join("src/lib.vx").is_file());

    // Add a C header in `vex_math/include/fastmath.h` and configure `[c]` in `vex_math/vmm.toml`
    std::fs::create_dir_all(math_dir.join("include")).unwrap();
    std::fs::write(
        math_dir.join("include/fastmath.h"),
        "#ifndef FASTMATH_H\n#define FASTMATH_H\nstatic inline int c_triple(int x) { return x * 3 + FASTMATH_BIAS; }\n#endif\n",
    )
    .unwrap();
    std::fs::write(
        math_dir.join("vmm.toml"),
        r#"[package]
name = "vex_math"
version = "0.1.0"
entry = "src/lib.vx"

[dependencies]

[c]
include_dirs = ["include"]
cflags = ["-DFASTMATH_BIAS=7"]
"#,
    )
    .unwrap();
    std::fs::write(
        math_dir.join("src/lib.vx"),
        "module vex_math;\n@c_import(\"fastmath.h\") as fm;\npub int add(int a, int b) { return a + b; }\npub int triple_biased(int x) { return fm.c_triple(x); }\ntest \"math lib unit test\" { assert_eq(add(2, 3), 5); assert_eq(triple_biased(10), 37); }\n",
    )
    .unwrap();
    std::fs::write(
        math_dir.join("src/vec.vx"),
        "module vex_math.vec;\npub struct Vec2 { pub int x; pub int y; }\npub int dot(Vec2 a, Vec2 b) { return a.x * b.x + a.y * b.y; }\n",
    )
    .unwrap();

    // Check and test library project standalone
    let math_proj = resolve_project_with_cache(&math_dir, false, &cache_dir).unwrap();
    assert!(math_proj.is_lib);
    assert!(check_project(&math_proj, false).is_ok());
    let math_test_art = build_project(&math_proj, false, true).unwrap();
    let math_test_out = Command::new(&math_test_art.exe_file).output().unwrap();
    assert!(math_test_out.status.success());
    assert!(String::from_utf8_lossy(&math_test_out.stdout).contains("test vex_math :: math lib unit test ... ok"));

    // 2. Create a binary application `my_game` and add `vex_math` as a path dependency
    let app_dir = ws.join("my_game");
    new_project(&app_dir, false).unwrap();
    assert_eq!(find_project_root(&app_dir.join("src")).unwrap(), app_dir);

    let proj = add_dependency_with_cache(
        &app_dir,
        "vex_math",
        DependencySpec {
            path: Some("../vex_math".into()),
            ..Default::default()
        },
        &cache_dir,
    )
    .unwrap();

    // Verify lockfile generation
    let lock = Lockfile::load(&app_dir.join("vmm.lock")).unwrap().unwrap();
    assert_eq!(lock.version, 1);
    assert_eq!(lock.packages.len(), 1);
    assert_eq!(lock.packages[0].name, "vex_math");
    assert_eq!(lock.packages[0].source, "path+../vex_math");

    // Write `my_game/src/main.vx`, a local module `my_game/src/player.vx`, and an integration test `my_game/tests/game_test.vx`
    std::fs::write(
        app_dir.join("src/player.vx"),
        "module my_game.player;\nimport vex_math.vec.Vec2;\npub struct Player { pub Vec2 pos; pub int score; }\n",
    )
    .unwrap();
    std::fs::write(
        app_dir.join("src/main.vx"),
        "module main;\n@c_import(\"stdio.h\") as io;\nimport vex_math;\nimport vex_math.vec;\nimport my_game.player.Player;\nint main() {\n    Player p = Player { pos: vec.Vec2 { x: 3, y: 4 }, score: vex_math.triple_biased(5) };\n    int d = vec.dot(p.pos, vec.Vec2 { x: 2, y: 10 });\n    io.printf(\"score=%d dot=%d\\n\", p.score, d);\n    return 0;\n}\n",
    )
    .unwrap();
    std::fs::create_dir_all(app_dir.join("tests")).unwrap();
    std::fs::write(
        app_dir.join("tests/game_test.vx"),
        "module game_test;\nimport vex_math;\nimport vex_math.vec;\ntest \"integration math and vec\" {\n    assert_eq(vex_math.add(10, 20), 30);\n    assert_eq(vec.dot(vec.Vec2 { x: 1, y: 2 }, vec.Vec2 { x: 3, y: 4 }), 11);\n}\n",
    )
    .unwrap();

    // Build debug binary, verify generated C is clean, and run it
    let art1 = build_project(&proj, false, false).unwrap();
    assert!(!art1.cached);
    // Debug builds are incremental: one C file per module plus the shared header.
    let files: Vec<String> = std::fs::read_dir(&art1.c_file).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert!(art1.c_file.join("my_game.h").is_file() && art1.c_file.join("main.c").is_file(), "{files:?}");
    assert_eq!(art1.units.map(|(n, t)| n == t), Some(true));
    assert!(art1.exe_file.is_file());
    let run_out = Command::new(&art1.exe_file).output().unwrap();
    assert!(run_out.status.success());
    assert_eq!(String::from_utf8_lossy(&run_out.stdout), "score=22 dot=46\n");

    // Rebuild without changes -> should hit content-hashed build cache!
    let art2 = build_project(&proj, false, false).unwrap();
    assert!(art2.cached);

    // Build & run project tests (`src/*.vx` + `tests/*.vx`)
    let test_art = build_project(&proj, false, true).unwrap();
    let test_run = Command::new(&test_art.exe_file).output().unwrap();
    assert!(test_run.status.success());
    let test_stdout = String::from_utf8_lossy(&test_run.stdout);
    assert!(test_stdout.contains("test game_test :: integration math and vec ... ok"), "{test_stdout}");

    // Clean removes target/
    clean_project(&app_dir).unwrap();
    assert!(!app_dir.join("target").exists());

    // Test `vmm init` in an existing directory
    let init_dir = ws.join("init_pkg");
    std::fs::create_dir_all(&init_dir).unwrap();
    init_project(&init_dir, false).unwrap();
    let init_manifest = Manifest::load(&init_dir.join("vmm.toml")).unwrap();
    assert_eq!(init_manifest.package.name, "init_pkg");
}

#[test]
fn implicit_std_presets_and_opt_out() {
    use crate::vmm::{Manifest, build_project, check_project, new_project, resolve_project_with_cache};

    if crate::driver::std_package_dir().is_none() {
        return;
    }
    let ws = scratch("implicit-std");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();
    let cache_dir = ws.join("cache");

    // `vmm new` (binary): hello world through `std.log`, no `std` dependency declared.
    let app = ws.join("hello_app");
    new_project(&app, false).unwrap();
    assert!(std::fs::read_to_string(app.join("src/main.vx")).unwrap().contains("import std.io;"));
    let manifest = Manifest::load(&app.join("vmm.toml")).unwrap();
    assert!(manifest.package.std && manifest.dependencies.is_empty());
    assert!(!manifest.to_toml_string().contains("std ="));
    let proj = resolve_project_with_cache(&app, false, &cache_dir).unwrap();
    let art = build_project(&proj, false, false).unwrap();
    let run = Command::new(&art.exe_file).output().unwrap();
    assert!(run.status.success());
    assert_eq!(String::from_utf8_lossy(&run.stdout), "Hello from Vex!\n");

    // `vmm new --lib`: the library preset uses std too and its test passes.
    let lib = ws.join("hello_lib");
    new_project(&lib, true).unwrap();
    let lib_proj = resolve_project_with_cache(&lib, false, &cache_dir).unwrap();
    assert!(check_project(&lib_proj, false).is_ok());
    let test_art = build_project(&lib_proj, false, true).unwrap();
    let test_run = Command::new(&test_art.exe_file).output().unwrap();
    assert!(test_run.status.success(), "{}", String::from_utf8_lossy(&test_run.stdout));

    // `std = false` opts out: the manifest round-trips it and `import std.log` no longer resolves.
    let manifest_path = app.join("vmm.toml");
    let text = std::fs::read_to_string(&manifest_path).unwrap().replace("version = \"0.1.0\"\n", "version = \"0.1.0\"\nstd = false\n");
    std::fs::write(&manifest_path, &text).unwrap();
    let manifest = Manifest::load(&manifest_path).unwrap();
    assert!(!manifest.package.std);
    assert!(manifest.to_toml_string().contains("std = false\n"));
    let no_std = resolve_project_with_cache(&app, false, &cache_dir).unwrap();
    assert!(check_project(&no_std, false).is_err());

    // Plain single-file compiles see std as well, unless `no_std` is set.
    let file = ws.join("single.vx");
    std::fs::write(&file, "module single;\nimport std.core;\nint main() { return core.min(3, 0); }\n").unwrap();
    let read = |p: &Path| std::fs::read_to_string(p).ok();
    let out = crate::driver::compile_project(&file, &read, &Default::default());
    assert!(out.c_code.is_some(), "{}", out.render_diagnostics(false));
    let cfg = crate::driver::CompileConfig { no_std: true, ..Default::default() };
    let out = crate::driver::compile_project(&file, &read, &cfg);
    assert!(out.diags.list.iter().any(|d| d.code == "E0583"));
}

#[test]
fn vmm_git_dependency_lock_and_update() {
    use crate::vmm::{
        DependencySpec, Lockfile, add_dependency_with_cache, build_project, resolve_project_with_cache,
        new_project,
    };

    let ws = scratch("vmm-git");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();
    let cache_dir = ws.join("git-cache");

    // Create a local Git repository acting as a remote Vex library `vex_rng`
    let remote_repo = ws.join("remote_vex_rng");
    new_project(&remote_repo, true).unwrap();
    std::fs::write(
        remote_repo.join("src/lib.vx"),
        "module vex_rng;\npub int seed_value() { return 101; }\n",
    )
    .unwrap();

    let git = |args: &[&str]| {
        let st = Command::new("git")
            .arg("-C")
            .arg(&remote_repo)
            .args(args)
            .status()
            .expect("git must be installed");
        assert!(st.success(), "git {:?} failed", args);
    };
    git(&["init", "-b", "main"]);
    git(&["config", "user.email", "test@vex.dev"]);
    git(&["config", "user.name", "Vex Test"]);
    git(&["add", "."]);
    git(&["commit", "-m", "Initial commit v0.1.0"]);
    let rev1 = String::from_utf8(
        Command::new("git")
            .arg("-C")
            .arg(&remote_repo)
            .args(["rev-parse", "HEAD"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_string();

    // Create consumer project and `vmm add vex_rng --git <remote_repo> --branch main`
    let app_dir = ws.join("consumer");
    new_project(&app_dir, false).unwrap();
    std::fs::write(
        app_dir.join("src/main.vx"),
        "module main;\n@c_import(\"stdio.h\") as io;\nimport vex_rng;\nint main() { io.printf(\"%d\\n\", vex_rng.seed_value()); return 0; }\n",
    )
    .unwrap();

    let proj1 = add_dependency_with_cache(
        &app_dir,
        "vex_rng",
        DependencySpec {
            git: Some(remote_repo.to_string_lossy().into_owned()),
            branch: Some("main".into()),
            ..Default::default()
        },
        &cache_dir,
    )
    .unwrap();

    let lock1 = Lockfile::load(&app_dir.join("vmm.lock")).unwrap().unwrap();
    assert_eq!(lock1.packages[0].rev.as_deref(), Some(rev1.as_str()));

    let art1 = build_project(&proj1, false, false).unwrap();
    let out1 = Command::new(&art1.exe_file).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out1.stdout), "101\n");

    // Advance the remote repository with a new commit (returns 202)
    std::fs::write(
        remote_repo.join("src/lib.vx"),
        "module vex_rng;\npub int seed_value() { return 202; }\n",
    )
    .unwrap();
    git(&["add", "."]);
    git(&["commit", "-m", "Update seed_value to 202"]);
    let rev2 = String::from_utf8(
        Command::new("git")
            .arg("-C")
            .arg(&remote_repo)
            .args(["rev-parse", "HEAD"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_string();
    assert_ne!(rev1, rev2);

    // Resolving with `force_update = false` respects `vmm.lock` (stays on rev1 = 101)
    let proj_locked = resolve_project_with_cache(&app_dir, false, &cache_dir).unwrap();
    assert_eq!(proj_locked.lockfile.packages[0].rev.as_deref(), Some(rev1.as_str()));

    // Running `vmm update` (`force_update = true`) fetches rev2, updates `vmm.lock`, and rebuilds with 202
    let proj_updated = resolve_project_with_cache(&app_dir, true, &cache_dir).unwrap();
    assert_eq!(proj_updated.lockfile.packages[0].rev.as_deref(), Some(rev2.as_str()));
    let art2 = build_project(&proj_updated, false, false).unwrap();
    assert!(!art2.cached);
    let out2 = Command::new(&art2.exe_file).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out2.stdout), "202\n");
}

#[test]
fn lsp_capabilities_recovery_hover_def_refs_completion_rename_and_codelens() {
    use crate::lsp::WorkspaceState;

    let ws = scratch("lsp-suite");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();

    let math_file = ws.join("math.vx");
    let main_file = ws.join("main.vx");

    let math_src = "module math;\npub struct Vec2 { pub int x; pub int y; }\npub int length_sq(Vec2* self) { return self.x * self.x + self.y * self.y; }\npub void scale(mut Vec2* self, int factor) { self.x *= factor; self.y *= factor; }\n";
    let main_src = "module main;\nimport math;\nimport math.Vec2;\nint main() {\n    mut Vec2 v = Vec2 { x: 3, y: 4 };\n    v.scale(2);\n    int len = v.length_sq();\n    return len;\n}\ntest \"vec test\" {\n    math.Vec2 a = Vec2 { x: 1, y: 2 };\n    assert_eq(a.x, 1);\n}\n";

    std::fs::write(&math_file, math_src).unwrap();
    std::fs::write(&main_file, main_src).unwrap();

    let mut state = WorkspaceState::new();
    state.root_dir = Some(ws.clone());
    state.overlays.insert(main_file.clone(), main_src.to_string());
    state.analyze_workspace(Some(&main_file));

    // 1. Clean diagnostics on valid workspace
    let diags = state.collect_diagnostics();
    for list in diags.values() {
        assert!(list.is_empty(), "expected no diagnostics, got: {list:?}");
    }

    // 2. Hover on `v` in `v.scale(2);` (line 5, col 4)
    let hover_v = state.hover(&main_file, 5, 4).expect("expected hover on `v`");
    let hover_text = hover_v["contents"]["value"].as_str().unwrap();
    assert!(hover_text.contains("(local) mut Vec2 v"), "unexpected hover: {hover_text}");

    // 3. Go-to-definition on `scale` in `v.scale(2);` (line 5, col 7) -> points to `math.vx` line 3
    let def_scale = state.definition(&main_file, 5, 7).expect("expected definition for `scale`");
    assert!(def_scale["uri"].as_str().unwrap().ends_with("math.vx"));
    assert_eq!(def_scale["range"]["start"]["line"].as_u64(), Some(3));

    // 4. Find references on `Vec2` in `math.vx` (line 1, col 12) -> finds declaration + usages across `math.vx` and `main.vx`
    let refs = state.references(&math_file, 1, 12, true);
    assert!(refs.len() >= 4, "expected at least 4 references to Vec2, got: {refs:?}");

    // 5. Signature help inside `v.scale(2)` at line 5, col 12
    let sig = state.signature_help(&main_file, 5, 12).expect("expected signatureHelp");
    let sig_label = sig["signatures"][0]["label"].as_str().unwrap();
    assert!(sig_label.contains("void scale(int factor)"), "unexpected signature help: {sig_label}");

    // 6. Document symbols, workspace symbols, and CodeLenses
    let doc_syms = state.document_symbols(&math_file);
    assert_eq!(doc_syms.len(), 3);
    assert_eq!(doc_syms[0]["name"].as_str(), Some("Vec2"));
    let ws_syms = state.workspace_symbols("length");
    assert_eq!(ws_syms.len(), 1);
    assert_eq!(ws_syms[0]["name"].as_str(), Some("length_sq"));

    let lenses = state.code_lenses(&main_file);
    assert_eq!(lenses.len(), 2);
    assert_eq!(lenses[0]["command"]["command"].as_str(), Some("vex.runMain"));
    assert_eq!(lenses[1]["command"]["command"].as_str(), Some("vex.runTest"));

    // 7. Rename `length_sq` -> `mag_sq` across `math.vx` and `main.vx`
    let edit = state.rename(&main_file, 6, 18, "mag_sq").expect("expected rename edit");
    let changes = edit["changes"].as_object().unwrap();
    assert_eq!(changes.len(), 2, "expected edits in both math.vx and main.vx: {changes:?}");

    // 8. Fault-tolerant parser recovery & trailing-dot completion!
    // Simulate user typing `v.` mid-function before `return len;`
    let incomplete_src = "module main;\nimport math;\nimport math.Vec2;\nint main() {\n    mut Vec2 v = Vec2 { x: 3, y: 4 };\n    v.\n    int len = v.length_sq();\n    return len;\n}\n";
    state.overlays.insert(main_file.clone(), incomplete_src.to_string());
    state.analyze_workspace(Some(&main_file));

    // Dot completion right after `v.` (line 5, col 6) must still know `v` is `Vec2` and suggest `x`, `y`, `length_sq`, `scale`!
    let completions = state.completion(&main_file, 5, 6);
    let labels: Vec<&str> = completions.iter().filter_map(|c| c["label"].as_str()).collect();
    assert!(labels.contains(&"x"), "expected field `x` in dot completions, got: {labels:?}");
    assert!(labels.contains(&"y"), "expected field `y` in dot completions, got: {labels:?}");
    assert!(labels.contains(&"scale"), "expected method `scale` in dot completions, got: {labels:?}");
    assert!(labels.contains(&"length_sq"), "expected method `length_sq` in dot completions, got: {labels:?}");

    // And statements after the syntax error (`int len = v.length_sq();`) must still be bound!
    let hover_len = state.hover(&main_file, 6, 8).expect("expected hover on `len` after syntax error");
    assert!(hover_len["contents"]["value"].as_str().unwrap().contains("int len"));
}



fn zig_toolchain(target: &str) -> Option<crate::toolchain::Toolchain> {
    let tc = crate::toolchain::Toolchain::select(Some("zig"), Some(target), false).ok();
    if tc.is_none() {
        eprintln!("skipping: zig not available");
    }
    tc
}

fn cross_build_hello(target: &str, name: &str) -> Option<(crate::toolchain::Toolchain, PathBuf)> {
    let tc = zig_toolchain(target)?;
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/hello/src/main.vx");
    let cfg = crate::driver::CompileConfig { toolchain: Some(tc.clone()), ..Default::default() };
    let out = crate::driver::compile_project(&path, &|p| std::fs::read_to_string(p).ok(), &cfg);
    let c = out.c_code.clone().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    let dir = scratch(name);
    let c_file = dir.join("hello.c");
    std::fs::write(&c_file, c).unwrap();
    let exe = tc.exe_name(&dir.join("hello"));
    let mut include_dirs = vec![path.parent().unwrap().to_path_buf()];
    include_dirs.extend(out.package_roots);
    let job = crate::toolchain::CcJob {
        c_file: &c_file,
        exe: &exe,
        release: true,
        include_dirs,
        lib_dirs: vec![],
        libs: vec![],
        cflags: vec![],
        cpp_shim: None,
        progress: crate::progress::Progress::silent(),
    };
    tc.compile(&job).unwrap();
    Some((tc, exe))
}

#[test]
fn zig_cross_compiles_static_linux_binary() {
    let Some((tc, exe)) = cross_build_hello("linux-static", "cross-musl") else { return };
    let bytes = std::fs::read(&exe).unwrap();
    assert_eq!(&bytes[..4], b"\x7fELF");
    assert!(!bytes.windows(7).any(|w| w == b"ld-linu"), "musl build must not need a dynamic loader");
    if tc.runs_on_host() {
        let run = Command::new(&exe).output().unwrap();
        assert!(run.status.success());
        assert!(String::from_utf8_lossy(&run.stdout).contains("Hello from Vex!"));
    }
}

#[test]
fn zig_cross_compiles_windows_exe() {
    let Some((_, exe)) = cross_build_hello("windows", "cross-win") else { return };
    assert_eq!(exe.extension().and_then(|e| e.to_str()), Some("exe"));
    assert_eq!(&std::fs::read(&exe).unwrap()[..2], b"MZ");
}

#[test]
fn c_import_long_follows_target_data_model() {
    use crate::types::{IntKind, Type, TypePool};
    let dir = scratch("long-model");
    std::fs::write(dir.join("lm.h"), "long lm_get(unsigned long x);\n").unwrap();
    for (target, long_32) in [("windows", true), ("linux-static", false)] {
        let Some(tc) = zig_toolchain(target) else { return };
        let h = crate::c_import::import_header_cached("lm.h", std::slice::from_ref(&dir), &[], None, &tc).unwrap();
        assert_eq!(h.long_32, long_32);
        let mut pool = TypePool::default();
        let f = &h.funcs["lm_get"];
        let (ret, param) = (h.resolve(&f.ret, &mut pool), h.resolve(&f.params[0], &mut pool));
        let (want_ret, want_param) = if long_32 { (IntKind::I32, IntKind::U32) } else { (IntKind::I64, IntKind::U64) };
        assert_eq!(pool.get(ret), &Type::Int(want_ret), "{target}");
        assert_eq!(pool.get(param), &Type::Int(want_param), "{target}");
    }
}

#[test]
fn m6_systems_example_interfaces_generics_fn_pointers_reflection() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/systems/src/main.vx");
    let read = |p: &Path| std::fs::read_to_string(p).ok();

    let out = compile(&path, &read, &[]);
    let c = out.c_code.as_ref().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    // Monomorphized instances, vtables and reflection arrays are emitted; generic definitions are not.
    assert!(c.contains("static float systems_total_area__systems_Circle(const vx_slice_systems_Circle shapes);"), "{c}");
    assert!(c.contains("struct systems_Stack__int {"), "{c}");
    assert!(!c.contains("systems_Stack {"), "{c}");
    assert!(c.contains("static const systems_Shape_VTable systems_Circle__systems_Shape__vtable"), "{c}");
    assert!(c.contains("static const systems_Route_Entry vx_collect_systems_Route[2]"), "{c}");
    assert!(c.contains(".offset = offsetof(systems_Pos, z)"), "{c}");
    let (ok, err) = clang_strict(c, "m6-systems");
    assert!(ok, "clang rejected M6 C:\n{err}\n{c}");
    let stdout = build_and_run(&out, "m6-systems-run");
    for line in [
        "circle area 12.0 (after scale through `mut Shape`)",
        "fallback shape area 6.0",
        "draw_all 37",
        "focus 5",
        "render 93",
        "total_area 15.0",
        "grown radius 4.0",
        "choose 7 1.5 5",
        "stack top 20 len 2",
        "box empty -> -1",
        "box full -> 9",
        "fn pointers 5 20 2",
        "route /double weight=0 f(7)=14",
        "route /square weight=3 f(7)=49",
        "cmd inc(41) = 42",
        "cmd neg(41) = -41",
        "component Pos tag=pos size=12",
        "field z offset=8 type=f32",
        "serialize x as \"px\"",
        "serialize z as \"pz\"",
    ] {
        assert!(stdout.contains(line), "missing `{line}` in:\n{stdout}");
    }

    let test_out = crate::driver::compile_with_mode(&path, &read, &[], true);
    let test_c = test_out.c_code.as_ref().unwrap_or_else(|| panic!("{}", test_out.render_diagnostics(false)));
    let (tok, terr) = clang_strict(test_c, "m6-systems-test");
    assert!(tok, "clang rejected M6 test C:\n{terr}");
    let test_stdout = build_and_run(&test_out, "m6-systems-test-run");
    assert!(test_stdout.contains("test result: ok. 2 passed; 0 failed; 2 total"), "{test_stdout}");
}

#[test]
fn m6_diagnostics() {
    let iface = "interface Shape { f32 area(self); void scale(mut self, f32 k); }\n";
    let circle = "struct C : Shape { f32 r; }\nf32 area(C* self) { return self.r; }\nvoid scale(mut C* self, f32 k) {}\n";
    let cases: Vec<(&str, String)> = vec![
        ("E0831", format!("{iface}struct C : Shape {{ f32 r; }}\nf32 area(C* self) {{ return self.r; }}\nvoid main() {{}}")),
        ("E0831", format!("{iface}struct C : Shape {{ f32 r; }}\nf32 area(mut C* self) {{ return self.r; }}\nvoid scale(mut C* self, f32 k) {{}}\nvoid main() {{}}")),
        ("E0830", format!("{iface}struct P {{ int x; }}\nf32 tot<T: Shape>(T* x) {{ return x.area(); }}\nvoid main() {{ P p = P{{}}; _ = tot(&p); }}")),
        ("E0596", format!("{iface}{circle}void main() {{ mut C c = C{{}}; Shape s = &c; s.scale(2); }}")),
        ("E0801", format!("{iface}void f(Shape? s) {{ _ = s.area(); }}\nvoid main() {{}}")),
        ("E0308", format!("{iface}struct P {{ int x; }}\nvoid main() {{ P p = P{{}}; Shape s = &p; }}")),
        ("E0308", format!("{iface}{circle}void main() {{ C c = C{{}}; mut Shape s = &c; }}")),
        ("E0599", "void f<T>(T x) { x.area(); }\nvoid main() {}".into()),
        ("E0596", format!("{iface}void f<T: Shape>(T x) {{ x.scale(2); }}\nvoid main() {{}}")),
        ("E0369", "T m<T>(T a, T b) { if (a > b) { return a; } return b; }\nvoid main() {}".into()),
        ("E0107", "struct L<T> { T v; }\nvoid main() { L<int, int> x = L<int>{}; }".into()),
        ("E0107", "struct L<T> { T v; }\nvoid f(L x) {}\nvoid main() {}".into()),
        ("E0282", "T z<T>() { mut T x; return x; }\nvoid main() { var a = z(); }".into()),
        ("E0843", "T id<T>(T x) { return x; }\nvoid main() { fn(int) -> int f = id; }".into()),
        ("E0841", "attribute R for fn(int) -> int { string p; }\n@R(\"x\") int f(f32 a) { return 1; }\nvoid main() {}".into()),
        ("E0840", "attribute R for fn(int) -> int { string p; }\n@R(\"x\") struct S { int a; }\nvoid main() {}".into()),
        ("E0840", "attribute R for struct { string p; }\nstruct S { @R(\"x\") int a; }\nvoid main() {}".into()),
        ("E0842", "attribute A { int x; }\nvoid main() { var e = @collect(A); }".into()),
        ("E0203", "@Nope int f() { return 1; }\nvoid main() {}".into()),
        ("E0015", "attribute A { int x; }\nint g = 3;\n@A(g) int f() { return 1; }\nvoid main() {}".into()),
        ("E0801", "void main() { (fn() -> void)? f = null; f(); }".into()),
        ("E0308", "int a(int x) { return x; }\nvoid main() { fn(f32) -> int f = a; }".into()),
        ("E0205", "struct S { mut int a; }\nvoid main() {}".into()),
        ("E0428", "int f() { return 1; }\nint f() { return 2; }\nvoid main() {}".into()),
        ("E0592", "struct S { int a; }\nint f(S* self) { return 1; }\nint f(S* self) { return 2; }\nvoid main() {}".into()),
        ("E0515", format!("{iface}{circle}Shape mk() {{ C c = C{{}}; Shape s = &c; return s; }}\nvoid main() {{}}")),
        ("E0834", "void f<T>(T x) { T* p = &x; f(p); }\nvoid main() { f(1); }".into()),
        ("E0833", format!("{iface}struct G<T> : Shape {{ T v; }}\nvoid main() {{}}")),
        ("E0404", "struct S { int a; }\nvoid f<T: S>(T x) {}\nvoid main() {}".into()),
    ];
    for (code, body) in cases {
        let src = format!("module t;\n{body}\n");
        let got = codes(&src);
        assert_eq!(got, vec![code], "for:\n{src}\ngot {got:?}");
    }
    // Methods of different types may share a name; the C names stay unique.
    let c = c_of(&format!("module t;\n{iface}{circle}struct R : Shape {{ f32 w; }}\nf32 area(R* self) {{ return self.w; }}\nvoid scale(mut R* self, f32 k) {{}}\nvoid main() {{ R r = R {{ w: 1.0 }}; C c = C {{ r: 2.0 }}; _ = r.area() + c.area(); }}\n"));
    assert!(c.contains("static float t_R_area(const t_R* const self);"), "{c}");
    let (ok, err) = clang_strict(&c, "m6-method-names");
    assert!(ok, "{err}");
}

#[test]
fn m6_lsp_handles_generics_and_synthetic_decls() {
    use crate::lsp::WorkspaceState;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/systems/src");
    let main_file = root.join("main.vx");
    let src = std::fs::read_to_string(&main_file).unwrap();
    let mut state = WorkspaceState::new();
    state.root_dir = Some(root.clone());
    state.overlays.insert(main_file.clone(), src.clone());
    state.analyze_workspace(Some(&main_file));
    for list in state.collect_diagnostics().values() {
        assert!(list.is_empty(), "expected no diagnostics, got: {list:?}");
    }
    // Every position must answer without panicking (instances and entry structs are compiler-made decls).
    for (line, text) in src.lines().enumerate() {
        for col in 0..=text.len() as u32 {
            let _ = state.hover(&main_file, line as u32, col);
            let _ = state.definition(&main_file, line as u32, col);
            let _ = state.signature_help(&main_file, line as u32, col);
        }
    }
    let _ = state.completion(&main_file, 60, 8);
    let syms = state.document_symbols(&main_file);
    assert!(syms.iter().any(|s| s["name"].as_str() == Some("Shape")), "{syms:?}");
    let hover = state.hover(&main_file, 77, 10).map(|h| h["contents"]["value"].as_str().unwrap_or("").to_string()).unwrap_or_default();
    assert!(hover.contains("Shape"), "hover on `s`: {hover}");
}

#[test]
fn m6_operator_bounds() {
    let src = r#"module ops;
@c_import("stdio.h") as io;

T max<T: ord>(T a, T b) {
    if (a > b) { return a; }
    return b;
}

T clamp<T: ord>(T x, T lo, T hi) {
    if (x < lo) { return lo; }
    if (x > hi) { return hi; }
    return x;
}

T sum<T: num>(T[] xs) {
    mut T total = 0;
    for (x in xs) { total += x; }
    return total;
}

T mean_ish<T: num>(T a, T b) { T one = 1; return (a + b) / (one + one); }
T neg<T: num>(T a) { return -a; }
T biggest<T: num>(T[] xs) {
    mut T best = xs[0];
    for (x in xs) { best = max(best, x); }   // num implies ord
    return best;
}

bool contains<T: eq>(T[] xs, T needle) {
    for (x in xs) { if (x == needle) { return true; } }
    return false;
}

enum Color { Red, Green }

void main() {
    int[3] ns = [1, 5, 3];
    f32[2] fs = [1.5, 2.25];
    u8[3] bs = [200, 50, 5];
    io.printf("%d %.2f %d %.2f\n", max(3, 7), clamp(1.5, 0.0, 1.0), sum(ns), sum(fs) as f64);
    io.printf("%d %d %d %d\n", sum(bs) as int, mean_ish(7, 3), neg(4), biggest(ns));
    string[2] names = ["a", "b"];
    Color[2] cs = [Color.Red, Color.Red];
    io.printf("%d %d %d\n", contains(names, "b") as int, contains(cs, Color.Green) as int, max('a', 'z') as int);
}
"#;
    let out = compile_str("ops.vx", src);
    let c = out.c_code.as_ref().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    // Instances use the plain C operators on concrete types.
    assert!(c.contains("static int32_t ops_max__int(const int32_t a, const int32_t b) {\n    if (a > b) {"), "{c}");
    assert!(c.contains("static uint8_t ops_sum__u8(const vx_slice_uint8_t xs);"), "{c}");
    let (ok, err) = clang_strict(c, "m6-ops");
    assert!(ok, "{err}");
    let stdout = build_and_run(&out, "m6-ops-run");
    assert_eq!(stdout, "7 1.00 9 3.75\n255 5 -4 5\n1 0 122\n");

    let cases: Vec<(&str, &str)> = vec![
        ("E0369", "bool f<T: eq>(T a, T b) { return a < b; }"),
        ("E0308", "T f<T: num>(T a) { return a + 2; }"),
        ("E0369", "T f<T: num>(T a, int b) { return a + b; }"),
        ("E0369", "T f<T: num>(T a) { return a & a; }"),
        ("E0369", "T f<T: ord>(T a) { return a * a; }"),
        ("E0830", "struct P { int x; }\nT m<T: ord>(T a, T b) { return a; }\nvoid g() { P p = P{}; _ = m(p, p); }"),
        ("E0830", "T m<T: ord>(T a, T b) { return a; }\nvoid g() { _ = m(\"a\", \"b\"); }"),
        ("E0830", "T m<T: ord>(T a, T b) { return a; }\nT g<T: eq>(T a) { return m(a, a); }"),
        ("E0428", "interface ord { int x(self); }"),
    ];
    for (code, body) in cases {
        let src = format!("module t;\n{body}\nvoid main() {{}}\n");
        assert_eq!(codes(&src), vec![code], "for:\n{src}");
    }
}

/// Compiles `main.vx` (written into `dir` with the given files) through the real file system.
fn compile_embed_project(dir: &Path, files: &[(&str, &[u8])], main: &str, embed_paths: crate::embed::EmbedPaths) -> Output {
    for (name, data) in files {
        let p = dir.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, data).unwrap();
    }
    let entry = dir.join("main.vx");
    std::fs::write(&entry, main).unwrap();
    let cfg = crate::driver::CompileConfig { embed_paths, ..Default::default() };
    crate::driver::compile_project(&entry, &|p| std::fs::read_to_string(p).ok(), &cfg)
}

#[test]
fn embed_files_and_directories() {
    use crate::embed::EmbedPaths;
    let dir = scratch("embed");
    let _ = std::fs::remove_dir_all(&dir);
    let files: &[(&str, &[u8])] = &[
        ("shaders/basic.vert", b"void main() {}\n"),
        ("shaders/post/bloom.glsl", b"bloom"),
        ("shaders/.cache", b"hidden files are skipped"),
        ("shaders/empty.frag", b""),
        ("models/w.bin", &[0, 1, 2, 255]),
    ];
    let main = r#"module main;
@c_import("stdio.h") as io;
pub string VERT = @embed("shaders/basic.vert");
u8[] WEIGHTS = @embed("models/w.bin", align: 64);
EmbedFile[] SHADERS = @embed_dir("shaders");
string empty() { return @embed("./shaders/empty.frag"); }
void main() {
    io.printf("%.*s", VERT.len as int, VERT.ptr);
    io.printf("%d %d %d\n", WEIGHTS.len as int, WEIGHTS[3] as int, empty().len as int);
    var again = @embed("shaders/basic.vert");
    io.printf("%d\n", again.len as int);
    for (f in SHADERS) { io.printf("%.*s=%d ", f.name.len as int, f.name.ptr, f.data.len as int); }
    for (f in @embed_dir("models")) { io.printf("%.*s\n", f.name.len as int, f.name.ptr); }
}
"#;
    let out = compile_embed_project(&dir, files, main, EmbedPaths::Absolute);
    let c = out.c_code.clone().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    // One array per file (deduplicated), referenced through `#embed`, with the alignment applied.
    assert_eq!(c.matches("#embed ").count(), 4, "{c}");
    assert!(c.contains("static alignas(64) const uint8_t"), "{c}");
    assert!(c.contains(r#".name = { (const uint8_t*)"post/bloom.glsl", 15 }"#), "{c}");
    assert!(!c.contains(".cache"));
    assert_eq!(out.embedded.len(), 4);
    let (ok, err) = clang_strict(&c, "embed-strict");
    assert!(ok, "{err}\n{c}");
    let stdout = build_and_run(&out, "embed-run");
    assert_eq!(stdout, "void main() {}\n4 255 0\n15\nbasic.vert=15 empty.frag=0 post/bloom.glsl=5 w.bin\n");

    // `vex emit -o dir/x.c`: paths relative to the C file; `--standalone`: inline bytes.
    let rel = compile_embed_project(&dir, &[], main, EmbedPaths::RelativeTo(dir.join("out"))).c_code.unwrap();
    assert!(rel.contains(r#"#embed "../shaders/basic.vert" suffix(,)"#), "{rel}");
    let inline = compile_embed_project(&dir, &[], main, EmbedPaths::Inline);
    let inline_c = inline.c_code.clone().unwrap();
    assert!(!inline_c.contains("#embed") && inline_c.contains("0x00, 0x01, 0x02, 0xff,"), "{inline_c}");
    assert_eq!(build_and_run(&inline, "embed-inline"), stdout);
}

#[test]
fn embed_diagnostics() {
    let base = scratch("embed-diag");
    let _ = std::fs::remove_dir_all(&base);
    let dir = base.join("pkg");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(base.join("outside.txt"), "x").unwrap();
    let files: &[(&str, &[u8])] = &[("bin.dat", &[0xff, 0xfe]), ("d/a.txt", b"a")];
    let codes_of = |src: &str| -> Vec<&'static str> {
        let out = compile_embed_project(&dir, files, &format!("module main;\n{src}\nvoid main() {{}}\n"), Default::default());
        out.diags.list.iter().map(|d| d.code).collect()
    };
    assert_eq!(codes_of(r#"u8[] a = @embed("missing.txt");"#), ["E0850"]);
    assert_eq!(codes_of(r#"u8[] a = @embed("d");"#), ["E0850"]);
    assert_eq!(codes_of(r#"EmbedFile[] a = @embed_dir("bin.dat");"#), ["E0850"]);
    assert_eq!(codes_of(r#"u8[] a = @embed("../outside.txt");"#), ["E0851"]);
    assert_eq!(codes_of(r#"u8[] a = @embed("/etc/hostname");"#), ["E0851"]);
    assert_eq!(codes_of(r#"string a = @embed("bin.dat");"#), ["E0852"]);
    assert_eq!(codes_of(r#"u8[] a = @embed("bin.dat");"#), Vec::<&str>::new());
    assert_eq!(codes_of(r#"u8[] a = @embed("bin.dat", align: 24);"#), ["E0853"]);
    assert_eq!(codes_of(r#"u8[] a = @embed("bin.dat", size: 2);"#), ["E0201"]);
    assert_eq!(codes_of(r#"string a = @embed("bin.dat" + "x");"#), ["E0201"]);
    assert_eq!(codes_of("void f() { @embed(\"d/a.txt\")[0] = 1; }"), ["E0594"]);
    // A package with `vmm.toml` may embed from next to `src/` (e.g. `assets/`), but not above it.
    std::fs::write(base.join("vmm.toml"), "").unwrap();
    assert_eq!(codes_of(r#"u8[] a = @embed("../outside.txt");"#), Vec::<&str>::new());
}

#[test]
fn vmm_single_unit_build_rebuilds_when_a_c_header_changes() {
    use crate::vmm::{build_project, new_project, resolve_project_with_cache};
    let ws = scratch("vmm-cheader");
    let _ = std::fs::remove_dir_all(&ws);
    let app = ws.join("app");
    new_project(&app, false).unwrap();
    std::fs::write(app.join("src/magic.h"), "static inline int magic(void) { return 1; }\n").unwrap();
    std::fs::write(
        app.join("src/main.vx"),
        "module main;\n@c_import(\"stdio.h\") as io;\n@c_import(\"magic.h\") as m;\nvoid main() { io.printf(\"%d\\n\", m.magic()); }\n",
    )
    .unwrap();
    let proj = resolve_project_with_cache(&app, false, &ws.join("cache")).unwrap();
    let run = |art: &crate::vmm::BuildArtifact| String::from_utf8(Command::new(&art.exe_file).output().unwrap().stdout).unwrap();
    // Release (and test) builds are one translation unit, cached by a fingerprint of the C code.
    let a1 = build_project(&proj, true, false).unwrap();
    assert_eq!(run(&a1), "1\n");
    assert!(build_project(&proj, true, false).unwrap().cached);
    // The C code is unchanged, but a header it includes changed: must rebuild.
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(app.join("src/magic.h"), "static inline int magic(void) { return 2; }\n").unwrap();
    let a2 = build_project(&proj, true, false).unwrap();
    assert!(!a2.cached);
    assert_eq!(run(&a2), "2\n");
    assert!(build_project(&proj, true, false).unwrap().cached);
}

#[test]
fn vmm_embed_assets_and_rebuild_on_change() {
    use crate::vmm::{build_project, emit_project, new_project, resolve_project_with_cache};
    let ws = scratch("vmm-embed");
    let _ = std::fs::remove_dir_all(&ws);
    let app = ws.join("app");
    new_project(&app, false).unwrap();
    std::fs::create_dir_all(app.join("assets")).unwrap();
    std::fs::write(app.join("assets/msg.txt"), "hello").unwrap();
    std::fs::write(
        app.join("src/main.vx"),
        "module main;\n@c_import(\"stdio.h\") as io;\nvoid main() { string m = @embed(\"../assets/msg.txt\"); io.printf(\"%.*s\\n\", m.len as int, m.ptr); }\n",
    )
    .unwrap();
    let proj = resolve_project_with_cache(&app, false, &ws.join("cache")).unwrap();
    let run = |art: &crate::vmm::BuildArtifact| String::from_utf8(Command::new(&art.exe_file).output().unwrap().stdout).unwrap();
    let a1 = build_project(&proj, false, false).unwrap();
    assert_eq!(run(&a1), "hello\n");
    assert!(build_project(&proj, false, false).unwrap().cached);
    // The C code is unchanged, but the embedded file changed: must rebuild.
    std::fs::write(app.join("assets/msg.txt"), "hello again").unwrap();
    let a2 = build_project(&proj, false, false).unwrap();
    assert!(!a2.cached);
    assert_eq!(run(&a2), "hello again\n");
    // `vmm emit` writes target/debug/app.c with `#embed` paths relative to it.
    let c_file = emit_project(&proj, false, false, false).unwrap().unwrap();
    assert!(std::fs::read_to_string(c_file).unwrap().contains(r#"#embed "../../assets/msg.txt" suffix(,)"#));
}

// ---- Conditional compilation (`@if`, spec/17-conditional-compilation.md) ----

fn compile_files(files: &[(&str, &str)], config: &crate::driver::CompileConfig) -> Output {
    let map: std::collections::HashMap<PathBuf, String> = files.iter().map(|(p, t)| (PathBuf::from(p), t.to_string())).collect();
    let read = move |p: &Path| map.get(p).cloned();
    crate::driver::compile_project(Path::new(files[0].0), &read, config)
}

fn target_config(triple: Option<&str>) -> crate::driver::CompileConfig {
    crate::driver::CompileConfig {
        toolchain: Some(crate::toolchain::Toolchain { kind: crate::toolchain::CcKind::Clang, program: PathBuf::from("clang"), target: triple.map(String::from) }),
        ..Default::default()
    }
}

const CFG_MAIN: &str = r#"module main;
@c_import("stdio.h") as c;

@if(target.os == "windows") {
    import plat.win;
    string os_name() { return win.NAME; }
} @else @if(target.os == "linux") {
    string os_name() { return "linux"; }
} @else {
    string os_name() { return "other"; }
}

@if(target.pointer_width == 64) pub int bits() { return 64; }
@if(target.pointer_width != 64) pub int bits() { return 32; }

void main() {
    @if(build.debug) {
        int mode = 1;
    } @else {
        int mode = 2;
    }
    @if(feature("fast")) c.printf("fast ");
    @if(define("LEVEL") >= 2 && define("NAME") == "x") c.printf("level ");
    string n = os_name();
    c.printf("%.*s %d %d\n", n.len as int, n.ptr, bits(), mode);
}
"#;
const CFG_WIN: &str = "module plat.win;\n@if(target.os == \"windows\");\npub string NAME = \"windows\";\n";

#[test]
fn cfg_selects_items_blocks_and_statements_per_target() {
    let files = [("main.vx", CFG_MAIN), ("plat/win.vx", CFG_WIN)];
    // Host build: only the host branch survives; the win32 module is never loaded.
    let out = compile_files(&files, &crate::driver::CompileConfig::default());
    let c = out.c_code.clone().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    assert!(!c.contains("plat_win"), "{c}");
    let (ok, err) = clang_strict(&c, "cfg-host");
    assert!(ok, "{err}");
    if cfg!(target_os = "linux") && cfg!(target_pointer_width = "64") {
        assert_eq!(build_and_run(&out, "cfg-host"), "linux 64 1\n");
    }

    // Windows target: the guarded module is imported and used.
    let out = compile_files(&files, &target_config(Some("x86_64-windows-gnu")));
    let c = out.c_code.clone().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    assert!(c.contains("plat_win_NAME"), "{c}");
    assert!(!c.contains("\"linux\""), "{c}");

    // 32-bit target, release, features and defines.
    let mut config = target_config(Some("x86-linux-musl"));
    config.release = true;
    config.features = vec!["fast".into()];
    config.defines = vec![("LEVEL".into(), "3".into()), ("NAME".into(), "x".into())];
    let out = compile_files(&files, &config);
    let c = out.c_code.clone().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    assert!(c.contains("return 32;") && !c.contains("return 64;"), "{c}");
    assert!(c.contains("mode = 2") && !c.contains("mode = 1"), "{c}");
    assert!(c.contains("\"fast \"") && c.contains("\"level \""), "{c}");
}

#[test]
fn cfg_diagnostics() {
    let files = [
        (
            "main.vx",
            r#"module main;
import plat.win;
@if(target.os == "windwos") void a() {}
@if(target.oss == "linux") void b() {}
@if(target.os) void c() {}
@if(1 + 2 == 3) void d() {}
@if(feature("nope")) void e() {}
@if(true);
void main() {}
"#,
        ),
        ("plat/win.vx", CFG_WIN),
    ];
    let mut config = target_config(Some("x86_64-linux-musl"));
    config.known_features = Some(vec!["fast".into()]);
    let out = compile_files(&files, &config);
    let codes: Vec<&str> = out.diags.list.iter().map(|d| d.code).collect();
    for code in ["E0860", "E0861", "E0862", "E0863", "E0864", "E0865"] {
        assert!(codes.contains(&code), "missing {code} in {codes:?}\n{}", out.render_diagnostics(false));
    }
    let r = out.render_diagnostics(false);
    assert!(r.contains("did you mean `\"windows\"`"), "{r}");

    // A guarded import of a guarded module is fine; inactive code may use unknown names and missing embeds.
    let ok = r#"module main;
@if(target.os == "windows") import plat.win;
@if(target.os == "windows") {
    u8[] ICON = @embed("missing.ico");
    void f() { undefined_thing(); }
}
void main() {
    @if(target.os == "windows") { win.nope(); }
}
"#;
    let out = compile_files(&[("main.vx", ok), ("plat/win.vx", CFG_WIN)], &target_config(Some("x86_64-linux-musl")));
    assert!(out.c_code.is_some(), "{}", out.render_diagnostics(false));
    assert_eq!(codes_of(&out), Vec::<&str>::new());
}

fn codes_of(out: &Output) -> Vec<&'static str> {
    out.diags.list.iter().map(|d| d.code).collect()
}

// ---- Incremental builds (split C per module) ----

/// Compiles split C strictly (every unit with -Werror), links it with clang and returns the program's stdout.
fn split_build_and_run_with_includes(split: &crate::c_emitter::SplitC, name: &str, include: &Path, extra_includes: &[PathBuf]) -> String {
    let dir = scratch(name);
    std::fs::write(dir.join("vx_program.h"), &split.header).unwrap();
    let mut objs = Vec::new();
    for (unit, code) in &split.units {
        let c = dir.join(format!("{unit}.c"));
        std::fs::write(&c, code).unwrap();
        let o = dir.join(format!("{unit}.o"));
        let mut cmd = Command::new("clang");
        cmd.args(["-std=c23", "-Wall", "-Wextra", "-pedantic", "-Werror", "-Wno-unused-variable", "-Wno-unused-but-set-variable", "-Wno-unused-parameter", "-c"])
            .arg("-I")
            .arg(&dir)
            .arg("-I")
            .arg(include);
        for inc in extra_includes {
            cmd.arg("-I").arg(inc);
        }
        let out = cmd.arg(&c).arg("-o").arg(&o).output().unwrap();
        assert!(out.status.success(), "unit {unit} rejected:\n{}\n{code}\n--- header ---\n{}", String::from_utf8_lossy(&out.stderr), split.header);
        // Equally clean under zig cc (the default toolchain) when available.
        if let Some(zig) = crate::toolchain::find_zig() {
            let mut zcmd = Command::new(zig);
            zcmd.args(["cc", "-std=c23", "-Wall", "-Wextra", "-pedantic", "-Werror", "-Wno-unused-variable", "-Wno-unused-but-set-variable", "-Wno-unused-parameter", "-c"])
                .arg("-I")
                .arg(&dir)
                .arg("-I")
                .arg(include);
            for inc in extra_includes {
                zcmd.arg("-I").arg(inc);
            }
            let out = zcmd
                .arg(&c)
                .arg("-o")
                .arg(dir.join(format!("{unit}.zig.o")))
                .output()
                .unwrap();
            assert!(out.status.success(), "zig cc rejected unit {unit}:\n{}", String::from_utf8_lossy(&out.stderr));
        }
        objs.push(o);
    }
    let exe = dir.join("prog");
    let mut lcmd = Command::new("clang");
    lcmd.args(&objs).arg("-o").arg(&exe);
    if cfg!(target_os = "linux") {
        lcmd.arg("-lm");
    }
    let st = lcmd.output().unwrap();
    assert!(st.status.success(), "link failed: {}", String::from_utf8_lossy(&st.stderr));
    let run = Command::new(&exe).output().unwrap();
    assert!(
        run.status.success(),
        "{name} failed ({:?})\nstdout:\n{}\nstderr:\n{}",
        run.status,
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    String::from_utf8(run.stdout).unwrap()
}

fn split_build_and_run(split: &crate::c_emitter::SplitC, name: &str, include: &Path) -> String {
    split_build_and_run_with_includes(split, name, include, &[])
}

#[test]
fn split_c_units_are_clean_and_match_unity_builds() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let read = |p: &Path| std::fs::read_to_string(p).ok();
    for ex in ["basics", "showcase", "systems", "parallel"] {
        let root = examples.join(ex).join("src");
        let path = root.join("main.vx");
        let unity = compile(&path, &read, &[]);
        let expected = build_and_run(&unity, &format!("unity-{ex}"));
        let (out, split) = crate::driver::compile_project_split(&path, &read, &Default::default(), "vx_program.h");
        let split = split.unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
        assert!(split.units.len() > 1 || ex == "basics", "{ex}: {:?}", split.units.iter().map(|u| &u.0).collect::<Vec<_>>());
        assert_eq!(split_build_and_run_with_includes(&split, &format!("split-{ex}"), &root, &out.package_roots), expected, "{ex}");
    }

    // Private items named from another unit get external linkage (a private function in a reflection table,
    // which lives in the data unit); private items used only in their own unit stay `static`.
    let files = [
        (
            "main.vx",
            r#"module main;
@c_import("stdio.h") as c;
import lib;
attribute Cmd for fn() -> int { string name; }
@Cmd("one") int one() { return 1; }
@Cmd("two") int two() { return 2; }
void main() {
    mut int t = 0;
    for (e in @collect(Cmd)) { t += e.func(); }
    lib.Named n = lib.make();
    c.printf("%d %d %d\n", t, lib.call_twice(), n.id);
}
"#,
        ),
        (
            "lib.vx",
            r#"module lib;
int secret() { return 20; }
int SECRET_BASE = 1;
pub struct Named { pub int id; }
pub Named make() { return Named { id: secret() + SECRET_BASE }; }
pub int call_twice() { return secret() * 2; }
"#,
        ),
    ];
    let config = crate::driver::CompileConfig::default();
    let map: std::collections::HashMap<PathBuf, String> = files.iter().map(|(p, t)| (PathBuf::from(p), t.to_string())).collect();
    let read = move |p: &Path| map.get(p).cloned();
    let (out, split) = crate::driver::compile_project_split(Path::new("main.vx"), &read, &config, "vx_program.h");
    let split = split.unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    assert!(split.header.contains("int32_t main_one(void);"), "{}", split.header);
    assert!(!split.header.contains("lib_secret"), "private, used only in its own unit: {}", split.header);
    assert!(split.units.iter().any(|(n, c)| n == "vx_data" && c.contains("vx_collect_main_Cmd")));
    assert_eq!(split_build_and_run(&split, "split-private", Path::new(".")), "3 40 21\n");
}

#[test]
fn incremental_build_recompiles_only_changed_units() {
    let Some(clang) = crate::toolchain::which("clang") else { return };
    let tc = crate::toolchain::Toolchain { kind: crate::toolchain::CcKind::Clang, program: clang, target: None };
    let dir = scratch("incremental");
    let src = dir.join("src");
    std::fs::create_dir_all(src.join("app")).unwrap();
    std::fs::write(src.join("main.vx"), "module main;\n@c_import(\"stdio.h\") as c;\nimport app.a;\nimport app.b;\nvoid main() { c.printf(\"%d\\n\", a.f() + b.g()); }\n").unwrap();
    std::fs::write(src.join("app/a.vx"), "module app.a;\npub int f() { return 1; }\n").unwrap();
    std::fs::write(src.join("app/b.vx"), "module app.b;\npub int g() { return 10; }\n").unwrap();
    let build = || {
        let read = |p: &Path| std::fs::read_to_string(p).ok();
        let config = crate::driver::CompileConfig { toolchain: Some(tc.clone()), ..Default::default() };
        let (out, split) = crate::driver::compile_project_split(&src.join("main.vx"), &read, &config, "vx_program.h");
        let split = split.unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
        let exe = dir.join("prog");
        let job = crate::toolchain::IncrementalJob {
            dir: &dir.join("build"),
            header_name: "vx_program.h",
            header: &split.header,
            units: &split.units,
            unit_keys: &[],
            exe: &exe,
            release: false,
            include_dirs: vec![src.clone()],
            lib_dirs: Vec::new(),
            libs: Vec::new(),
            cflags: Vec::new(),
            link_flags: Vec::new(),
            cpp_shim: None,
            progress: crate::progress::Progress::silent(),
        };
        let stats = tc.build_incremental(&job).unwrap();
        (stats, String::from_utf8(Command::new(&exe).output().unwrap().stdout).unwrap())
    };
    let (s1, o1) = build();
    assert_eq!((s1.compiled, s1.units, s1.linked, o1.as_str()), (3, 3, true, "11\n"));
    let (s2, _) = build();
    assert_eq!((s2.compiled, s2.linked), (0, false));
    // A body change recompiles one unit; a signature change touches the header and recompiles all.
    std::fs::write(src.join("app/b.vx"), "module app.b;\npub int g() { return 20; }\n").unwrap();
    let (s3, o3) = build();
    assert_eq!((s3.compiled, s3.linked, o3.as_str()), (1, true, "21\n"));
    std::fs::write(src.join("app/a.vx"), "module app.a;\npub i64 f() { return 2; }\n").unwrap();
    std::fs::write(src.join("main.vx"), "module main;\n@c_import(\"stdio.h\") as c;\nimport app.a;\nimport app.b;\nvoid main() { c.printf(\"%d\\n\", a.f() as int + b.g()); }\n").unwrap();
    let (s4, o4) = build();
    assert_eq!((s4.compiled, o4.as_str()), (3, "22\n"));
}

#[test]
fn assertions_safety_and_should_panic() {
    // 1. static_assert (top-level & in-block), debug_assert, panic (noreturn), discard `_ = ...`, and should_panic tests
    let src = r#"module safety;

int CAP = 16;
static_assert(CAP > 0 && (CAP & (CAP - 1)) == 0, "CAP must be a power of two");

struct Counter { int n; }
int get(Counter* self) { return self.n; }
int bump(mut Counter* self) { self.n += 1; return self.n; }

int checked_div(int a, int b) {
    assert(b != 0, "division by zero");
    debug_assert(a >= -1000 && a <= 1000);
    return a / b;
}

int must_be_positive(int x) {
    if (x > 0) {
        return x;
    }
    panic("expected positive number");
}

test "static_assert and pure asserts" {
    static_assert(2 + 2 == 4);
    mut Counter c = Counter { n: 5 };
    _ = c.bump();
    assert(c.get() == 6);
    assert_eq(checked_div(10, 2), 5);
    assert_eq(must_be_positive(3), 3);
}

test "helper assert crashes" should_panic("division by zero") {
    _ = checked_div(10, 0);
}

test "panic crashes with message" should_panic("expected positive number") {
    _ = must_be_positive(-1);
}

test "bounds check crashes" should_panic("out of bounds") {
    int[2] arr = [1, 2];
    int i = 5;
    _ = arr[i];
}

void main() {
    assert(checked_div(8, 2) == 4);
    debug_assert(CAP == 16);
}
"#;
    // Test mode: compile, strict C23 check, and run all 4 tests including 3 should_panic tests!
    let test_out = compile_test_str("safety.vx", src);
    let test_c = test_out.c_code.as_ref().unwrap_or_else(|| panic!("{}", test_out.render_diagnostics(false)));
    assert!(test_out.diags.list.is_empty(), "unexpected diagnostics:\n{}", test_out.render_diagnostics(false));
    let (ok, err) = clang_strict(test_c, "safety-test");
    assert!(ok, "clang rejected safety test C:\n{err}\n{test_c}");
    let stdout = build_and_run(&test_out, "safety-test-run");
    assert!(stdout.contains("4 passed; 0 failed"), "{stdout}");

    // Release build: assert stays active, debug_assert is stripped, bounds checks stay active (no #ifndef NDEBUG)
    let read = |_: &Path| Some(src.to_string());
    let rel_cfg = crate::driver::CompileConfig { release: true, ..Default::default() };
    let rel_out = crate::driver::compile_project(Path::new("safety.vx"), &read, &rel_cfg);
    let rel_c = rel_out.c_code.as_ref().unwrap_or_else(|| panic!("{}", rel_out.render_diagnostics(false)));
    assert!(!rel_c.contains("#ifndef NDEBUG"), "bounds checks must stay active in release:\n{rel_c}");
    assert!(rel_c.contains("division by zero"), "assert must stay active in release:\n{rel_c}");
    assert!(!rel_c.contains("CAP == 16"), "debug_assert must be stripped in release:\n{rel_c}");
    assert!(rel_c.contains("safety.vx:"), "assert must include Vex file:line location:\n{rel_c}");
    let (ok, err) = clang_strict(rel_c, "safety-rel");
    assert!(ok, "clang rejected safety release C:\n{err}\n{rel_c}");

    // 2. Side-effect-free assertion checks (E0870)
    assert_eq!(
        codes("module m; void main() { mut int x = 1; assert((x = 2) == 2); }"),
        vec!["E0870"]
    );
    assert_eq!(
        codes("module m; bool f(mut int* p) { return *p == 1; } void main() { mut int x = 1; assert(f(&mut x)); }"),
        vec!["E0870"]
    );
    assert_eq!(
        codes("module m; struct S { int n; } bool inc(mut S* self) { self.n += 1; return true; } void main() { mut S s = S{ n: 0 }; assert(s.inc()); }"),
        vec!["E0870"]
    );
    assert_eq!(
        codes("module m; struct S { int n; } bool inc(mut S* self) { self.n += 1; return true; } void main() { mut S s = S{ n: 0 }; debug_assert(s.inc()); }"),
        vec!["E0870"]
    );

    // 3. static_assert failures (E0871)
    assert_eq!(
        codes("module m; static_assert(1 == 2, \"bad math\"); void main() {}"),
        vec!["E0871"]
    );
    assert_eq!(
        codes("module m; void main() { int x = 1; static_assert(x == 1); }"),
        vec!["E0871"]
    );

    // 4. Unused return value warning (W0002) and explicit discard `_ = ...`
    assert_eq!(
        codes("module m; int f() { return 1; } void main() { f(); }"),
        vec!["W0002"]
    );
    assert!(
        codes("module m; int f() { return 1; } void main() { _ = f(); }").is_empty()
    );

    // 5. panic() marks trailing code unreachable (W0001) and satisfies non-void return
    assert_eq!(
        codes("module m; int f() { panic(\"boom\"); return 1; } void main() {}"),
        vec!["W0001"]
    );
}

#[test]
fn break_in_match_warning() {
    // Direct break in match arm inside a loop warns W0005 (not an error)
    assert_eq!(
        codes("module m; enum E { A, B } int main() { while (true) { E e = E.A; match (e) { E.A => break, E.B => {} } } return 0; }"),
        vec!["W0005"]
    );
    // Nested inside an if/block inside a match arm inside a for loop warns W0005
    assert_eq!(
        codes("module m; int main() { for (i in 0..3) { match (i) { 1 => { if (true) { break; } } else => {} } } return 0; }"),
        vec!["W0005"]
    );
    // Still warns after an inner loop inside the same match arm finishes
    assert_eq!(
        codes("module m; int main() { for (i in 0..3) { match (i) { 1 => { for (j in 0..2) { if (j == 1) break; } break; } else => {} } } return 0; }"),
        vec!["W0005"]
    );
    // continue inside match inside a loop is fine (no warning)
    assert!(
        codes("module m; int main() { for (i in 0..3) { match (i) { 1 => continue, else => {} } } return 0; }").is_empty()
    );
    // break inside a nested loop within a match arm exits that inner loop (no warning)
    assert!(
        codes("module m; int main() { int x = 1; match (x) { 1 => { for (i in 0..3) { if (i == 1) break; } } else => {} } return 0; }").is_empty()
    );
    // break after a match inside a loop is fine (in_match restored)
    assert!(
        codes("module m; int main() { for (i in 0..3) { match (i) { 1 => {} else => {} } break; } return 0; }").is_empty()
    );
    // break in match outside any loop reports E0268, not W0005
    assert_eq!(
        codes("module m; int main() { int x = 1; match (x) { 1 => break, else => {} } return 0; }"),
        vec!["E0268"]
    );
    // break in match inside parallel for reports E0906, not W0005
    assert_eq!(
        codes("module m; int main() { parallel for (i in 0..3) { match (i) { 1 => break, else => {} } } return 0; }"),
        vec!["E0906"]
    );
}

#[test]
fn fmt_and_lsp_formatting_and_on_type() {
    use crate::fmt::{FormatOptions, format_on_type, format_range, format_source};
    use crate::lsp::WorkspaceState;

    // 1. User's canonical match style from messy input
    let messy = "\
pub bool is_some < T > ( Option < T > * self ){
  match(self){
Option.Some{value}=>{
  _=value;
      return true;
      },
    Option.None=>return false,
        }
}
";
    let expected = "\
pub bool is_some<T>(Option<T>* self) {
    match (self) {
        Option.Some { value } => {
            _ = value;
            return true;
        },
        Option.None => return false,
    }
}
";
    let formatted = format_source(messy, FormatOptions::default());
    assert_eq!(formatted, expected);
    // Idempotent
    assert_eq!(format_source(&formatted, FormatOptions::default()), expected);

    // 2. Broken Enter-key bracket expansion (like std/src/core.vx)
    let broken_enter = "\
pub bool is_some<T>(Option<T>* self) {
    match (self) {

        }
}
";
    // Full format fixes the misaligned closing brace
    assert_eq!(
        format_source(broken_enter, FormatOptions::default()),
        "\
pub bool is_some<T>(Option<T>* self) {
    match (self) {

    }
}
"
    );
    // On-type formatting when pressing Enter (cursor on line 2) indents cursor line to 8 spaces
    // AND dedents the misaligned closing `}` on line 3 back to 4 spaces.
    let on_enter_edits = format_on_type(broken_enter, 2, "\n", FormatOptions::default());
    assert_eq!(on_enter_edits.len(), 2, "expected edits for line 2 and line 3, got: {on_enter_edits:?}");
    assert_eq!(on_enter_edits[0].line, 2);
    assert_eq!(on_enter_edits[0].new_text, "        ");
    assert_eq!(on_enter_edits[1].line, 3);
    assert_eq!(on_enter_edits[1].new_text, "    }");

    // On-type formatting when typing `}` on a misaligned line dedents it
    let on_brace_edits = format_on_type(broken_enter, 3, "}", FormatOptions::default());
    assert_eq!(on_brace_edits.len(), 1);
    assert_eq!(on_brace_edits[0].line, 3);
    assert_eq!(on_brace_edits[0].new_text, "    }");

    // 3. Generics, nested generics, pointers, comparisons, unary ops, struct inheritance, comments
    let tricky = "\
module m;
import game.combat.*;

// leading comment
struct Circle : Shape { pub f32 r; }

void f<T: Shape>(mut core.Box<core.Maybe<int>>* b, int[4] arr) {
    if (a < b && c > d) {
        foo(a < b, c > d);
        mut int x = -1;
        int y = arr[1..3][0] * 2;
        Shape s = &ci;
        mut Shape ms = &mut ci;
        *p += 1; // trailing comment
    } else {
        else_fn();
    }
}
";
    assert_eq!(format_source(tricky, FormatOptions::default()), tricky);

    // 4. Range formatting only edits lines in the requested range
    let range_edits = format_range(messy, 3, 4, FormatOptions::default());
    assert_eq!(range_edits.len(), 2);
    assert_eq!(range_edits[0].line, 3);
    assert_eq!(range_edits[0].new_text, "            _ = value;");
    assert_eq!(range_edits[1].line, 4);
    assert_eq!(range_edits[1].new_text, "            return true;");

    // 5. LSP WorkspaceState formatting endpoints (respecting overlays and FormatOptions)
    let mut state = WorkspaceState::new();
    let path = std::path::PathBuf::from("/tmp/vex-fmt-test.vx");
    state.overlays.insert(path.clone(), messy.to_string());
    let doc_edits = state.format_document(&path, FormatOptions::default());
    assert_eq!(doc_edits.len(), 1);
    assert_eq!(doc_edits[0]["newText"].as_str(), Some(expected));

    let two_space = state.format_document(&path, FormatOptions { indent_size: 2, insert_spaces: true });
    assert_eq!(two_space.len(), 1);
    assert!(two_space[0]["newText"].as_str().unwrap().contains("\n  match (self) {\n"));

    // Formatting an already-formatted file returns no edits
    state.overlays.insert(path.clone(), expected.to_string());
    assert!(state.format_document(&path, FormatOptions::default()).is_empty());

    // 6. All example .vx files round-trip idempotently
    for rel in [
        "examples/hello/src/main.vx",
        "examples/basics/src/main.vx",
        "examples/showcase/src/main.vx",
        "examples/systems/src/main.vx",
        "examples/systems/src/engine/core.vx",
    ] {
        let src = std::fs::read_to_string(rel).unwrap();
        let once = format_source(&src, FormatOptions::default());
        let twice = format_source(&once, FormatOptions::default());
        assert_eq!(once, twice, "formatter not idempotent on {rel}");
        assert_eq!(once, src, "formatter unexpectedly changed canonical example {rel}");
    }
}

#[test]
fn lsp_enum_variant_completion_in_match_and_expressions() {
    use crate::lsp::WorkspaceState;

    let ws = scratch("lsp-enum-dot");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();

    let core_file = ws.join("core.vx");
    let core_src = "\
module core;

pub enum Option<T> {
    Some { T value },
    None
}

pub Option<T> some<T>(T value) { return Option.Some { value: value }; }
pub Option<T> none<T>() { return Option.None; }

pub bool is_some<T>(Option<T>* self) {
    match (self) {
        Option.
    }
}
";
    std::fs::write(&core_file, core_src).unwrap();

    let mut state = WorkspaceState::new();
    state.root_dir = Some(ws.clone());
    state.overlays.insert(core_file.clone(), core_src.to_string());
    state.analyze_workspace(Some(&core_file));

    // Line 12: `        Option.` -> col 15 is right after the `.`
    let items = state.completion(&core_file, 12, 15);
    let labels: Vec<&str> = items.iter().filter_map(|c| c["label"].as_str()).collect();
    assert_eq!(labels, vec!["Some", "None"], "expected enum variants Some and None, got: {items:?}");
    assert_eq!(items[0]["detail"].as_str(), Some("Option.Some { T value }"));
    assert_eq!(items[1]["detail"].as_str(), Some("Option.None"));

    // Also test generic-qualified `Option<T>.` in expression position
    let expr_src = "\
module core;

pub enum Option<T> {
    Some { T value },
    None
}

pub Option<T> none<T>() {
    return Option<T>.
}
";
    state.overlays.insert(core_file.clone(), expr_src.to_string());
    state.analyze_workspace(Some(&core_file));
    let items2 = state.completion(&core_file, 8, 21);
    let labels2: Vec<&str> = items2.iter().filter_map(|c| c["label"].as_str()).collect();
    assert_eq!(labels2, vec!["Some", "None"], "expected enum variants for Option<T>., got: {items2:?}");
}

#[test]
fn doc_comments_parse_and_warnings() {
    let valid_src = "\
//// Section divider (regular comment, not a doc comment)
/// Module doc line 1.
///   Indented line 2.
module doc_test;

/// A custom attribute.
pub attribute Tag {
    /// Attribute field doc.
    string label;
}

/// Drawable interface.
pub interface Drawable {
    /// Draws the object.
    void draw(self);
}

/// 2D vector.
pub struct Vec2 : Drawable {
    /// X coordinate.
    pub f32 x;
    /// Y coordinate.
    pub f32 y;
}

/// Draws a Vec2.
pub void draw(Vec2* self) {}

/// Cardinal direction.
pub enum Dir {
    /// Upward.
    North,
    /// Downward.
    South,
}

/// Global gravity constant.
pub f32 GRAVITY = 9.81;

/// Scales `self` by `k`.
@Tag(label: \"math\")
pub void scale(mut Vec2* self, f32 k) {
    //// Regular divider inside body must not warn.
    self.x *= k;
    self.y *= k;
}

/// Guarded helper.
@if(true)
pub int guarded_fn() { return 1; }

int main() { return 0; }
";
    assert_eq!(codes(valid_src), Vec::<String>::new());

    // Dangling doc comments emit W0003 without failing parsing.
    let warn_src = "\
module doc_warn;

/// Dangling on static_assert.
static_assert(true);

/// Dangling on @if block.
@if(true) {
    int a() { return 1; }
}

pub struct S {
    pub int x;
    /// Trailing inside struct.
}

pub enum E {
    A,
    /// Trailing inside enum.
}

int main() {
    /// Inside function body.
    int x = 1;
    return x - 1;
}

/// Trailing at EOF.
";
    assert_eq!(codes(warn_src), vec!["W0003", "W0003", "W0003", "W0003", "W0003", "W0003"]);
}

#[test]
fn lsp_doc_comments_hover_completion_signature_help() {
    use crate::lsp::WorkspaceState;

    let ws = scratch("lsp-docs");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();

    let math_file = ws.join("math.vx");
    let math_src = "\
/// 2D vector utilities.
module math;

/// A 2D vector.
pub struct Vec2 {
    /// Horizontal component.
    pub f32 x;
    /// Vertical component.
    pub f32 y;
}

/// Cardinal direction.
pub enum Dir {
    /// Positive Y.
    North,
    /// Negative Y.
    South,
}

/// Default scale factor.
pub f32 DEFAULT_SCALE = 2.0;

/// Scales `self` in place by `k`.
pub void scale(mut Vec2* self, f32 k) {
    self.x *= k;
    self.y *= k;
}

/// Adds two numbers.
pub int add(int a, int b) {
    return a + b;
}
";

    let main_file = ws.join("main.vx");
    let main_src = "\
module main;
import math;

int main() {
    mut math.Vec2 v = math.Vec2 { x: 1.0, y: 2.0 };
    v.scale(math.DEFAULT_SCALE);
    math.Dir d = math.Dir.North;
    int s = math.add(1, 2);
    return s - 3;
}
";
    std::fs::write(&math_file, math_src).unwrap();
    std::fs::write(&main_file, main_src).unwrap();

    let mut state = WorkspaceState::new();
    state.root_dir = Some(ws.clone());
    state.overlays.insert(math_file.clone(), math_src.to_string());
    state.overlays.insert(main_file.clone(), main_src.to_string());
    state.analyze_workspace(Some(&main_file));

    // Hover on imported module `math` (line 1: `import math;`, col 8)
    let h_mod = state.hover(&main_file, 1, 8).expect("hover on module");
    assert!(h_mod["contents"]["value"].as_str().unwrap().contains("2D vector utilities."), "got: {h_mod}");

    // Hover on struct `Vec2` (line 4: `    mut math.Vec2 v = ...`, col 14)
    let h_struct = state.hover(&main_file, 4, 14).expect("hover on Vec2");
    assert!(h_struct["contents"]["value"].as_str().unwrap().contains("A 2D vector."), "got: {h_struct}");

    // Hover on field `x` in struct literal (line 4: `... { x: 1.0, ...`, col 34)
    let h_field = state.hover(&main_file, 4, 34).expect("hover on field x");
    assert!(h_field["contents"]["value"].as_str().unwrap().contains("Horizontal component."), "got: {h_field}");

    // Hover on method `scale` (line 5: `    v.scale(math.DEFAULT_SCALE);`, col 7)
    let h_method = state.hover(&main_file, 5, 7).expect("hover on scale");
    assert!(h_method["contents"]["value"].as_str().unwrap().contains("Scales `self` in place by `k`."), "got: {h_method}");

    // Hover on global `DEFAULT_SCALE` (line 5, col 19)
    let h_global = state.hover(&main_file, 5, 19).expect("hover on DEFAULT_SCALE");
    assert!(h_global["contents"]["value"].as_str().unwrap().contains("Default scale factor."), "got: {h_global}");

    // Hover on enum variant `North` (line 6: `    math.Dir d = math.Dir.North;`, col 27)
    let h_var = state.hover(&main_file, 6, 27).expect("hover on North");
    assert!(h_var["contents"]["value"].as_str().unwrap().contains("Positive Y."), "got: {h_var}");

    // Signature help on `math.add(1, 2)` (line 7: `    int s = math.add(1, 2);`, col 22)
    let sig = state.signature_help(&main_file, 7, 22).expect("signature help on add");
    assert_eq!(sig["signatures"][0]["documentation"]["value"].as_str(), Some("Adds two numbers."));

    // Dot completion on `v.` shows field and method docs
    let dot_src = "\
module main;
import math;

int main() {
    mut math.Vec2 v = math.Vec2 { x: 1.0, y: 2.0 };
    v.
    return 0;
}
";
    state.overlays.insert(main_file.clone(), dot_src.to_string());
    state.analyze_workspace(Some(&main_file));
    let items = state.completion(&main_file, 5, 6);
    let x_item = items.iter().find(|i| i["label"] == "x").expect("field x");
    assert_eq!(x_item["documentation"]["value"].as_str(), Some("Horizontal component."));
    let scale_item = items.iter().find(|i| i["label"] == "scale").expect("method scale");
    assert_eq!(scale_item["documentation"]["value"].as_str(), Some("Scales `self` in place by `k`."));

    // Module completion on `math.` shows item docs
    let mod_dot_src = "\
module main;
import math;

int main() {
    math.
    return 0;
}
";
    state.overlays.insert(main_file.clone(), mod_dot_src.to_string());
    state.analyze_workspace(Some(&main_file));
    let mod_items = state.completion(&main_file, 4, 9);
    let add_item = mod_items.iter().find(|i| i["label"] == "add").expect("fn add");
    assert_eq!(add_item["documentation"]["value"].as_str(), Some("Adds two numbers."));
}

#[test]
fn duplicate_decls_do_not_panic() {
    let src = r#"
module dup;

enum Result<T, E> { Ok { T value }, Err { E error } }
enum Result<T, E> { Ok { T value }, Err { E error } }

struct S { int x; }
struct S { int y; }

interface I { int f(self); }
interface I { int g(self); }

attribute Tag { string name; }
attribute Tag { int id; }

int G = 1;
int G = 2;

void main() {}
"#;
    let cs = codes(src);
    assert_eq!(cs.iter().filter(|&&c| c == "E0428").count(), 5, "got: {cs:?}");
}

#[test]
fn declaration_order_independence() {
    let src = r#"
module order;

// 1. static_assert and enum discriminants referencing globals declared at the bottom
static_assert(BASE == 10);
static_assert(FLAG);

enum Code {
    First = BASE,
    Second = BASE + 1
}

// 2. Function/struct signatures referencing Attr.Entry / Attr.Field before the attributes
int count_entries(Comp.Entry[] entries) {
    return entries.len as int;
}
int count_fields(Meta.Field[] fields) {
    return fields.len as int;
}

// 3. Generic struct with interface bound used in a signature before both the struct, the interface, and the impl
struct Holder {
    Box<Widget> boxed;
}
int read_holder(Holder* h) {
    return h.boxed.item.val();
}

// 4. Generic function signature referencing generic enum declared later
Result<T, E> ok_or<T, E>(Option<T> self, E error) {
    match (self) {
        Option.Some { value } => return Result.Ok { value: value };
        Option.None => return Result.Err { error: error };
    }
}

// 5. C emitter type ordering: Bag<Entity>, B[4]*, B[4][], fn(B[4]) -> B before Entity/B, plus self-referential Bag
struct World {
    Bag<Entity> entities;
    Node* root;
    Payload[4]* arr_ptr;
    Payload[4][] arr_slice;
    fn(Payload[4]) -> Payload cb;
    fn(fn(int) -> int) -> int nested_cb;
}

struct Node {
    int id;
    Bag<Node> children;
}

struct Bag<T> {
    T[] items;
}

struct Entity {
    int hp;
}

struct Payload {
    int n;
}

// Declarations referenced above:
enum Option<T> {
    Some { T value },
    None
}

enum Result<T, E> {
    Ok { T value },
    Err { E error }
}

struct Box<T: HasVal> {
    T item;
}

struct Widget : HasVal {
    int x;
}

int val(Widget* self) {
    return self.x;
}

interface HasVal {
    int val(self);
}

attribute Comp for struct {
    string label;
}

attribute Meta {
    int group;
}

@Comp("item")
struct Tagged {
    @Meta(1)
    int a;
}

int BASE = 10;
bool FLAG = true;

Payload echo_payload(Payload[4] arr) {
    return arr[0];
}

int apply_fn(fn(int) -> int f) {
    return f(21);
}

int dbl(int x) {
    return x * 2;
}

void main() {
    Option<int> o = Option.Some { value: 7 };
    Result<int, string> r = o.ok_or("no");
    mut int rv = 0;
    match (r) {
        Result.Ok { value } => rv = value;
        Result.Err { error } => { _ = error; };
    }
    Holder h = Holder { boxed: Box<Widget> { item: Widget { x: 5 } } };
    int hv = read_holder(&h);
    Bag<Entity> b = Bag<Entity> {};
    _ = b;
    int ce = count_entries(@collect(Comp));
    int cf = count_fields(@fields(Tagged, Meta));
    Code c = Code.Second;
    _ = rv;
    _ = hv;
    _ = ce;
    _ = cf;
    _ = c;
    _ = echo_payload;
    _ = apply_fn(dbl);
}
"#;
    let c = c_of(src);
    let (ok, err) = clang_strict(&c, "decl_order");
    assert!(ok, "C failed:\n{err}\n--- C ---\n{c}");

    // Ensure deferred bound checking still rejects structs that do not implement the bound.
    let bad = r#"
module bad_bound;

struct Holder {
    Box<Plain> b;
}

struct Box<T: HasVal> {
    T item;
}

struct Plain {
    int x;
}

interface HasVal {
    int val(self);
}

void main() {}
"#;
    assert!(codes(bad).contains(&"E0830"), "expected E0830, got: {:?}", codes(bad));
}

#[test]
fn layout_builtins_pointer_slices_and_pointer_casts() {
    let src = r#"module lay;
@c_import("stdio.h") as c;
@c_import("stdlib.h") as std;

struct Vec3 { f32 x; f32 y; f32 z; }
struct Pair { u8 a; f64 b; }

usize VEC_SIZE = @sizeof(Vec3);

usize size_of<T>() { return @sizeof(T); }

mut T[] alloc_array<T>(mut Arena* a, usize n) {
    mut u8[] raw = a.alloc_slice<u8>(n * @sizeof(T) + @alignof(T));
    usize base = raw.ptr as usize;
    usize pad = (@alignof(T) - base % @alignof(T)) % @alignof(T);
    mut u8* p = &mut raw[pad];
    return @slice(p as mut T*, n);
}

int main() {
    c.printf("%zu %zu %zu %zu\n", @sizeof(Vec3), @alignof(Pair), size_of<Pair>(), VEC_SIZE);
    mut Arena ar = Arena.create(1024);
    defer ar.destroy();
    mut f64[] xs = alloc_array<f64>(&mut ar, 4);
    for (i in 0..4) { xs[i] = (i as f64) * 1.5; }
    f64[] ro = @slice(xs.ptr, 2);
    usize addr = xs.ptr as usize;
    c.printf("%g %g len=%zu aligned=%d\n", xs[3], ro[1], ro.len, (addr % @alignof(f64)) == 0);
    if (var m = std.malloc(3)) {
        mut u8[] bytes = @slice(m as mut u8*, 3);
        bytes[0] = 7;
        c.printf("%d\n", bytes[0] as int);
        std.free(m);
    }
    return 0;
}"#;
    let out = compile_str("lay.vx", src);
    let c = out.c_code.as_ref().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    assert!(c.contains("static const size_t lay_VEC_SIZE = sizeof(lay_Vec3);"), "{c}");
    assert!(c.contains("return sizeof(lay_Pair);"), "generic instance must see the concrete type:\n{c}");
    assert!(c.contains("(size_t)(uintptr_t)xs.ptr"), "{c}");
    assert!(c.contains("(vx_slice_double){ .ptr = xs.ptr, .len = (size_t)(2) }"), "{c}");
    let (ok, err) = clang_strict(c, "layout");
    assert!(ok, "clang rejected layout C:\n{err}\n{c}");
    assert_eq!(build_and_run(&out, "layout-run"), "12 8 16 12\n4.5 1.5 len=2 aligned=1\n7\n");

    let cases: &[(&str, &[&str])] = &[
        ("int main() { usize n = @alignof(void); return 0; }", &["E0844"]),
        ("int main() { mut Arena a = Arena.create(64); mut void* p = a.alloc<int>(); var s = @slice(p, 1); a.destroy(); return 0; }", &["E0845"]),
        ("int main() { int x = 3; var s = @slice(x, 1); return 0; }", &["E0845"]),
        ("void f(int? p) { var s = @slice(p, 1); } int main() { return 0; }", &["E0801"]),
        // a read-only pointer cannot become a writable slice
        ("void f(int* p) { mut int[] s = @slice(p, 1); } int main() { return 0; }", &["E0308"]),
        // `@slice` keeps the pointer's origin
        ("int[] bad() { mut Arena a = Arena.create(64); return @slice(a.alloc<int>(), 1); } int main() { return 0; }", &["E0598"]),
        ("int[] bad() { int x = 1; return @slice(&x, 1); } int main() { return 0; }", &["E0515"]),
        // an address as an integer carries no lifetime
        ("usize ok() { mut Arena a = Arena.create(64); usize r = a.alloc<int>() as usize; a.destroy(); return r; } int main() { return 0; }", &[]),
        ("int main() { usize n = 5; int* p = n as int*; return 0; }", &["E0605"]),
        ("int main() { int x = 1; u32 v = &x as u32; return 0; }", &["E0605"]),
    ];
    for (body, want) in cases {
        assert_eq!(codes(&format!("module m; {body}")), *want, "{body}");
    }
}

#[test]
fn lsp_completion_at_import_and_cfg() {
    use crate::lsp::WorkspaceState;

    let ws = scratch("lsp-at-import");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(ws.join("game")).unwrap();
    std::fs::write(ws.join("game/math.vx"), "module game.math;\n\npub struct Vec2 { pub f32 x; }\npub int add(int a, int b) { return a + b; }\n").unwrap();
    std::fs::write(ws.join("util.vx"), "module util;\n\npub int one() { return 1; }\n").unwrap();
    let main_file = ws.join("main.vx");
    let labels = |items: &[serde_json::Value]| items.iter().map(|i| i["label"].as_str().unwrap().to_string()).collect::<Vec<_>>();

    let mut state = WorkspaceState::new();
    let mut check = |src: &str, line: u32, col: u32| {
        state.overlays.insert(main_file.clone(), src.to_string());
        state.analyze_workspace(Some(&main_file));
        state.completion(&main_file, line, col)
    };

    // `@c_i` at top level: directives with snippet text edits covering only the typed identifier.
    let items = check("module main;\n@c_i\nint main() { return 0; }\n", 1, 4);
    let ci = items.iter().find(|i| i["label"] == "@c_import").expect("@c_import offered");
    assert_eq!(ci["textEdit"]["range"]["start"]["character"], 1);
    assert_eq!(ci["textEdit"]["range"]["end"]["character"], 4);
    assert!(ci["textEdit"]["newText"].as_str().unwrap().starts_with("c_import(\""));
    assert!(labels(&items).contains(&"@if".to_string()));

    // `@` in an expression: builtins only, no `@c_import`.
    let items = check("module main;\nint main() {\n    usize n = @s\n    return 0;\n}\n", 2, 16);
    let l = labels(&items);
    assert!(l.contains(&"@sizeof".to_string()) && l.contains(&"@slice".to_string()), "got {l:?}");
    assert!(!l.contains(&"@c_import".to_string()), "got {l:?}");

    // `import ` lists on-disk modules and directories; `import game.` lists the directory's modules.
    let l = labels(&check("module main;\nimport \nint main() { return 0; }\n", 1, 7));
    assert!(l.contains(&"game".to_string()) && l.contains(&"util".to_string()), "got {l:?}");
    let l = labels(&check("module main;\nimport game.m\nint main() { return 0; }\n", 1, 13));
    assert_eq!(l, vec!["math".to_string()]);

    // `import game.math.` on a loaded module lists its public items and `*`.
    let l = labels(&check("module main;\nimport game.math;\nimport game.math.\nint main() { return 0; }\n", 2, 17));
    assert!(l.contains(&"Vec2".to_string()) && l.contains(&"add".to_string()) && l.contains(&"*".to_string()), "got {l:?}");

    // Inside `@if(`: condition vocabulary, and `target.` fields.
    let l = labels(&check("module main;\n@if(t\nint main() { return 0; }\n", 1, 5));
    assert!(l.contains(&"target".to_string()) && l.contains(&"feature".to_string()), "got {l:?}");
    let l = labels(&check("module main;\n@if(target.\nint main() { return 0; }\n", 1, 11));
    assert_eq!(l, vec!["os", "arch", "abi", "pointer_width"]);
}

#[test]
fn generic_call_infers_from_expected_type() {
    let src = r#"
module main;

enum Option<T> { Some { T value }, None }
enum Result<T, E> { Ok { T value }, Err { E error } }
Option<T> some<T>(T value) { return Option.Some { value: value }; }
Option<T> none<T>() { return Option.None; }
Result<T, E> ok<T, E>(T value) { return Result.Ok { value: value }; }
Result<T, E> err<T, E>(E error) { return Result.Err { error: error }; }
enum AllocError { Overflow }

Option<usize> checked(usize a) {
    if (a > 100) return none();
    return some(a);
}

Result<mut T*, AllocError> wrap<T>(mut T* p, bool fail) {
    if (fail) return err(AllocError.Overflow);
    return ok(p);
}

void take(Option<i64> o) { _ = o; }

int main() {
    Option<i64> big = some(5);
    Option<int> n = none();
    mut int x = 1;
    Result<mut int*, AllocError> p = wrap(&mut x, false);
    take(some(7));
    _ = big; _ = n; _ = p;
    _ = checked(1);
    return 0;
}
"#;
    let c = c_of(src);
    assert!(c.contains("some__i64"), "expected `some` instantiated at i64 from the declared type:\n{c}");

    // Non-literal arguments still win over the expected type: the mismatch is reported, not re-inferred.
    let bad = r#"
module main;
enum Option<T> { Some { T value }, None }
Option<T> some<T>(T value) { return Option.Some { value: value }; }
int main() {
    string s = "x";
    Option<int> o = some(s);
    _ = o;
    return 0;
}
"#;
    assert_eq!(codes(bad), vec!["E0308"]);
}

#[test]
fn lsp_signature_help_while_typing() {
    use crate::lsp::WorkspaceState;

    let ws = scratch("lsp-sig-typing");
    let main_file = ws.join("main.vx");
    let src = "\
module main;
struct V { int x; }
struct W { V inner; }
int add(int a, int b) { return a + b; }
int get(V* self, int k) { return self.x + k; }
int main() {
    V v = V { x: 1 };
    W w = W { inner: v };
    int b = add(1, \"a,b\", 
}
";
    let mut state = WorkspaceState::new();
    state.overlays.insert(main_file.clone(), src.to_string());
    state.analyze_workspace(Some(&main_file));
    let sig = |line: u32, col: u32, text: &str, state: &mut WorkspaceState| {
        let mut s = src.lines().collect::<Vec<_>>();
        s[line as usize] = text;
        state.overlays.insert(main_file.clone(), s.join("\n"));
        state.analyze_workspace(Some(&main_file));
        state.signature_help(&main_file, line, col)
    };

    // Unclosed call: commas inside strings don't count; the active parameter is clamped.
    let h = sig(8, 25, "    int b = add(1, \"a,b\", ", &mut state).expect("signature for unclosed add(");
    assert_eq!(h["signatures"][0]["label"], "int add(int a, int b)");
    assert_eq!(h["activeParameter"], 1);
    let h = sig(8, 16, "    int b = add(", &mut state).expect("signature right after `(`");
    assert_eq!(h["activeParameter"], 0);

    // Method through a field: `self` is hidden.
    let h = sig(8, 24, "    int b = w.inner.get(", &mut state).expect("signature for method");
    assert_eq!(h["signatures"][0]["label"], "int get(int k)");

    // Not inside a call.
    assert!(sig(8, 14, "    int b = 1;", &mut state).is_none());
}

#[test]
fn empty_struct_emits_iso_c() {
    // A stateless struct (e.g. an allocator implementing an interface) must not emit `struct S {};`,
    // which is a GNU extension (-Wgnu-empty-struct under -pedantic).
    let src = "\
module e;
interface Counter { int next(mut self); }
struct Zero : Counter {}
int next(mut Zero* self) { return 0; }
int main() {
    mut Zero z = Zero {};
    mut Counter c = &mut z;
    return c.next();
}
";
    let c = c_of(src);
    assert!(c.contains("char vx_empty;"), "got:\n{c}");
    let (ok, err) = clang_strict(&c, "empty-struct");
    assert!(ok, "clang rejected the generated C:\n{err}");
}

#[test]
fn mut_slice_coerces_to_read_only_slice_in_c() {
    // `mut T[]` and `T[]` are different C structs; every implicit conversion needs the helper, and
    // the operand must be evaluated once (`next()` has a side effect).
    let src = "\
module s;
struct H { mut u8[] buf; }
mut int calls = 0;
mut u8[4] storage;
usize len_of(u8[] x) { return x.len; }
usize via_param(mut u8[] m) { return len_of(m); }
mut u8[] next() { calls += 1; return &mut storage; }
int main() {
    mut u8[] m = &mut storage;
    u8[] r = m;
    H h = H { buf: m };
    usize a = len_of(m) + len_of(h.buf) + via_param(m) + r.len + len_of(next());
    if (calls != 1) { return 1; }
    return (a - 20) as int;
}
";
    let out = compile_str("s.vx", src);
    let c = out.c_code.clone().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    assert!(c.contains("vx_slice_uint8_t_from_mut("), "got:\n{c}");
    let (ok, err) = clang_strict(&c, "mut-slice-coerce");
    assert!(ok, "clang rejected the generated C:\n{err}");
    build_and_run(&out, "mut-slice-coerce-run");
}

/// Builds `out` with clang (`-pthread`) and runs it with `VEX_WORKERS` set, returning stdout.
fn build_and_run_workers(out: &Output, name: &str, workers: &str, extra: &[&str]) -> Option<String> {
    let dir = scratch(name);
    let c_file = dir.join("prog.c");
    let exe = dir.join("prog");
    std::fs::write(&c_file, out.c_code.as_ref().unwrap()).unwrap();
    let status = Command::new("clang").args(["-std=c23", "-pthread", "-g", "-O1"]).args(extra).arg("-o").arg(&exe).arg(&c_file).status().unwrap();
    if !status.success() {
        return None;
    }
    let run = Command::new(&exe).env("VEX_WORKERS", workers).output().unwrap();
    let stderr = String::from_utf8_lossy(&run.stderr).into_owned();
    assert!(run.status.success() && !stderr.contains("ThreadSanitizer"), "{name} failed:\n{stderr}");
    Some(String::from_utf8(run.stdout).unwrap())
}

#[test]
fn parallel_for_reduce_atomics_mutex_scope_and_jobs() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/parallel/src/main.vx");
    let out = compile(&path, &|p: &Path| std::fs::read_to_string(p).ok(), &[]);
    let c = out.c_code.clone().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    let (ok, err) = clang_strict(&c, "parallel-example");
    assert!(ok, "clang rejected the generated C:\n{err}");
    let expected = "total=112 fastest=7 collisions=8 updates=64 frame=1 grand=20100 small=100\n";
    // Worker threads, and everything inline (sequential semantics must hold).
    for w in ["4", "0"] {
        assert_eq!(build_and_run_workers(&out, &format!("parallel-run-{w}"), w, &[]).unwrap(), expected);
    }
    // ThreadSanitizer over the runtime and the lowering, where the toolchain supports it.
    if cfg!(target_os = "linux")
        && let Some(stdout) = build_and_run_workers(&out, "parallel-tsan", "4", &["-fsanitize=thread"])
    {
        assert_eq!(stdout, expected);
    }
}

#[test]
fn context_fields_qualified_access_jobs_and_restore() {
    let files = [
        (
            "main.vx",
            r#"module main;
import log;
import mem2;
@c_import("stdio.h") as c;
pub context { u64 request_id = 0; }
int level() { return ctx.log.level; }
u64 id() { return ctx.request_id; }
int alloc_id() { return ctx.allocator.id(); }
void main() {
    ctx.level = 5;
    ctx.request_id = 9;
    mut mem2.Bump b = mem2.Bump { n: 3 };
    int before = alloc_id();
    {
        var old = ctx.allocator;
        ctx.allocator = &mut b;
        defer ctx.allocator = old;
        mut int lv = 0;
        mut u64 got = 0;
        mut int al = 0;
        scope {
            var a = spawn level();
            var r = spawn id();
            var x = spawn alloc_id();
            lv = a.wait();
            got = r.wait();
            al = x.wait();
        }
        c.printf("%d %d %d %d\n", lv, got as int, al, before);
    }
    mut int[8] lens;
    parallel for (i, mut l* in lens) {
        string s = string.format(ctx.temp, "n%d", (i * 10) as int);
        *l = s.len as int;
    }
    c.printf("%d %d %d\n", alloc_id(), lens[0], lens[7]);
}
"#,
        ),
        ("log.vx", "module log;\npub context { int level = 1; }\n"),
        (
            "mem2.vx",
            r#"module mem2;
pub interface Alloc { int id(self); }
struct Heap : Alloc {}
int id(Heap* self) { return 7; }
pub struct Bump : Alloc { pub int n; }
pub int id(Bump* self) { return self.n; }
mut Heap heap = Heap {};
pub context { mut Alloc allocator = &mut heap; }
"#,
        ),
    ];
    let out = compile_files(&files, &Default::default());
    let c = out.c_code.clone().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    assert!(c.contains("thread_local vx_context vx_ctx"), "got:\n{c}");
    let (ok, err) = clang_strict(&c, "ctx-fields");
    assert!(ok, "clang rejected the generated C:\n{err}");
    assert_eq!(build_and_run_workers(&out, "ctx-fields-run", "2", &[]).unwrap(), "5 9 3 7\n7 2 3\n");

    // A name declared by two modules must be qualified.
    let amb = [
        ("main.vx", "module main;\nimport a;\nimport b;\nvoid main() { int x = ctx.level; int y = ctx.a.level; }\n"),
        ("a.vx", "module a;\npub context { int level = 1; }\n"),
        ("b.vx", "module b;\npub context { int level = 2; }\n"),
    ];
    let out = compile_files(&amb, &Default::default());
    let codes: Vec<&str> = out.diags.list.iter().map(|d| d.code).collect();
    assert_eq!(codes, vec!["E0909"], "{}", out.render_diagnostics(false));

    // Private fields are only visible in their own module.
    let private = [("main.vx", "module main;\nimport a;\nvoid main() { int x = ctx.secret; }\n"), ("a.vx", "module a;\ncontext { int secret = 1; }\n")];
    let out = compile_files(&private, &Default::default());
    assert!(out.diags.list.iter().any(|d| d.code == "E0901"), "{}", out.render_diagnostics(false));
}

#[test]
fn concurrency_diagnostics() {
    let cases: &[(&str, &str)] = &[
        ("E0902", "void main() { mut int total = 0; int[4] xs = [1,2,3,4]; parallel for (x in xs) { total += x; } }"),
        ("E0902", "mut int g; void main() { parallel for (i in 0..4) { g = i; } }"),
        ("E0906", "void main() { parallel for (i in 0..4) { if (i == 2) { break; } } }"),
        ("E0906", "int f() { parallel for (i in 0..4) { return 1; } return 0; } void main() { _ = f(); }"),
        ("E0907", "void main() { mut atomic<int> a; a += 1; }"),
        ("E0907", "void main() { mut atomic<int> a; int b = a; }"),
        ("E0908", "void take(atomic<int> a) {} void main() {}"),
        ("E0908", "void main() { mut atomic<int> a; var b = a; }"),
        ("E0910", "void main() { int t = 0; parallel for (i in 0..4) reduce(+: t) { } }"),
        ("E0910", "void main() { mut bool f = false; parallel for (i in 0..4) reduce(+: f) { } }"),
        ("E0911", "void work(mut int* p) { *p = 1; } void main() { mut int x = 0; Job j = spawn work(&mut x); j.wait(); }"),
        ("E0912", "struct C { int n; } mut Mutex<C> m; mut C*? keep = null; void main() { mut C* c = m.lock(); keep = c; m.unlock(); }"),
        ("E0912", "struct C { int n; } mut Mutex<C> m; void main() { mut C* c = m.lock(); m.unlock(); c.n = 1; }"),
        ("E0913", "void main() { mut atomic<f32> a; }"),
        ("E0913", "void main() { parallel for (mut int i = 0; i < 4; i += 1) {} }"),
        ("E0913", "void main() { mut atomic<int> a; int x = a.load(MemoryOrder.release); }"),
        ("E0903", "struct W { int a; int b; } void wa(mut W* w) {} void wb(mut int* x) {} void main() { mut W w; scope { spawn wa(&mut w); spawn wb(&mut w.b); } }"),
        ("E0903", "void wb(mut int* x) {} void main() { mut int[4] xs; scope { for (i in 0..4) { spawn wb(&mut xs[0]); } } }"),
        ("E0903", "void f(mut u64[] o) {} void main() { mut u64[10] n; scope { spawn f(n[0..6]); spawn f(n[5..10]); } }"),
        ("E0904", "void wb(mut int* x) { *x = 1; } void main() { mut int x = 0; scope { spawn wb(&mut x); int z = x; } }"),
        ("E0904", "int rd(int* x) { return *x; } void main() { mut int y = 0; scope { spawn rd(&y); y = 3; } }"),
        ("E0914", "int one() { return 1; } void main() { mut Job<int> keep = spawn one(); scope { keep = spawn one(); } _ = keep.wait(); }"),
        ("E0905", "void main() { mut Arena a = Arena.create(64); scope { spawn a.reset(); } }"),
        ("E0900", "context { int temp = 1; } void main() {}"),
        ("E0900", "context { int* p; } void main() {}"),
        ("E0901", "void main() { int x = ctx.nope; }"),
        ("E0597", "pub context { int? p = null; } void main() { int x = 1; ctx.p = &x; }"),
        ("E0598", "mut int*? keep = null; void main() { parallel for (i in 0..4) { mut int* p = ctx.temp.alloc<int>(); keep = p; } }"),
    ];
    for (code, body) in cases {
        let got = codes(&format!("module t;\n{body}\n"));
        assert!(got.contains(code), "expected {code} for `{body}`, got {got:?}");
    }
    // Accepted: disjoint spawns, waiting before reuse, restoring a context field, the loop-index rule,
    // writes through the element binding, atomics/mutexes through read-only pointers.
    let ok: &[&str] = &[
        "struct W { int a; int b; } void wi(mut int* x) {} void main() { mut W w; scope { spawn wi(&mut w.a); spawn wi(&mut w.b); } }",
        "void f(mut u64[] o) {} void main() { mut u64[10] n; scope { spawn f(n[0..5]); spawn f(n[5..10]); } }",
        "void wb(mut int* x) { *x = 1; } void main() { mut int x = 0; scope { var j = spawn wb(&mut x); j.wait(); x = 2; } }",
        "pub context { int? p = null; } void main() { int x = 1; var old = ctx.p; ctx.p = &x; defer ctx.p = old; }",
        "void main() { mut int[8] out; int[8] xs = [1,2,3,4,5,6,7,8]; parallel for (i, x in xs) { out[i] = x * 2; } }",
        "struct P { int v; } void main() { mut P[4] ps; parallel for (mut p* in ps) { p.v += 1; } }",
        "struct S { atomic<int> n; Mutex<int> m; } void touch(S* s) { s.n.add(1); mut int* v = s.m.lock(); *v += 1; s.m.unlock(); } mut S g; void main() { parallel for (i in 0..8) { touch(&g); } }",
        "void main() { mut int t = 0; mut int hi = 0; parallel for (i in 0..10) reduce(+: t, max: hi) { t += i; if (i > hi) { hi = i; } } }",
        // Deferred `unlock()` / `destroy()` run at block exit, after the uses below them.
        "struct C { int n; } mut Mutex<C> m; void main() { mut C* c = m.lock(); defer m.unlock(); c.n = 1; }",
        "void main() { mut Arena a = Arena.create(64); mut int* p = a.alloc<int>(); defer a.destroy(); *p = 1; }",
        // Methods on global atomics, mutexes and arenas.
        "mut Arena ga; mut atomic<int> gn; void main() { ga = Arena.create(64); mut int* p = ga.alloc<int>(); *p = gn.load(); }",
    ];
    for body in ok {
        let out = compile_str("t.vx", &format!("module t;\n{body}\n"));
        assert!(out.c_code.is_some(), "expected `{body}` to compile:\n{}", out.render_diagnostics(false));
    }
}

#[test]
fn lsp_auto_import_completion_and_quick_fix() {
    use crate::lsp::WorkspaceState;

    let ws = scratch("lsp-auto-import");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(ws.join("src/gfx")).unwrap();
    let std_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("std");
    std::fs::write(
        ws.join("vmm.toml"),
        format!("[package]\nname = \"game\"\nversion = \"0.1.0\"\nentry = \"src/main.vx\"\n\n[dependencies]\nstd = {{ path = {:?} }}\n", std_root.display().to_string()),
    )
    .unwrap();
    std::fs::write(ws.join("src/gfx/color.vx"), "module gfx.color;\npub struct Rgb { pub u8 r; }\npub Rgb red() { return Rgb { r: 255 }; }\nint secret() { return 1; }\n").unwrap();
    let main_file = ws.join("src/main.vx");

    // Completion while typing `HeapAll`: offers `HeapAllocator` from a std module nobody imports yet,
    // and accepting it inserts the import after the `module` line.
    let typing = "module main;\n\nvoid main() {\n    mut HeapAll\n}\n";
    std::fs::write(&main_file, typing).unwrap();
    let mut state = WorkspaceState::new();
    state.root_dir = Some(ws.clone());
    state.overlays.insert(main_file.clone(), typing.to_string());
    state.analyze_workspace(Some(&main_file));
    let items = state.completion(&main_file, 3, 15);
    let heap = items.iter().find(|i| i["label"] == "HeapAllocator").unwrap_or_else(|| panic!("no HeapAllocator in {items:?}"));
    assert_eq!(heap["detail"], "import std.mem.heap_allocator.HeapAllocator");
    let edit = &heap["additionalTextEdits"][0];
    assert_eq!(edit["newText"], "\nimport std.mem.heap_allocator.HeapAllocator;\n");
    assert_eq!(edit["range"]["start"]["line"], 1);

    // Local modules on disk too, public items only; after existing imports the edit goes below them.
    let typing2 = "module main;\nimport std.core;\n\nvoid main() {\n    re\n}\n";
    state.overlays.insert(main_file.clone(), typing2.to_string());
    state.analyze_workspace(Some(&main_file));
    let items = state.completion(&main_file, 4, 6);
    let red = items.iter().find(|i| i["label"] == "red").unwrap_or_else(|| panic!("no red in {items:?}"));
    assert_eq!(red["detail"], "import gfx.color.red");
    assert_eq!(red["additionalTextEdits"][0]["newText"], "import gfx.color.red;\n");
    assert_eq!(red["additionalTextEdits"][0]["range"]["start"]["line"], 2);
    assert!(!items.iter().any(|i| i["label"] == "secret"), "private items must not be offered");

    // Quick fix on the "cannot find type" diagnostic.
    let broken = "module main;\n\nvoid main() {\n    mut HeapAllocator h = HeapAllocator {};\n}\n";
    state.overlays.insert(main_file.clone(), broken.to_string());
    state.analyze_workspace(Some(&main_file));
    let uri = crate::lsp::path_to_uri(&main_file);
    let diags = state.collect_diagnostics().remove(&uri).unwrap_or_default();
    assert!(diags.iter().any(|d| d["code"] == "E0412"), "{diags:?}");
    let actions = state.code_actions(&main_file, &json_context(diags));
    let fix = actions.iter().find(|a| a["title"] == "Import `HeapAllocator` from `std.mem.heap_allocator`").unwrap_or_else(|| panic!("{actions:?}"));
    let edits = &fix["edit"]["changes"][uri.as_str()];
    assert_eq!(edits[0]["newText"], "\nimport std.mem.heap_allocator.HeapAllocator;\n");

    // With the import added, the program checks cleanly.
    let fixed = "module main;\n\nimport std.mem.heap_allocator.HeapAllocator;\n\nvoid main() {\n    mut HeapAllocator h = HeapAllocator {};\n}\n";
    state.overlays.insert(main_file.clone(), fixed.to_string());
    state.analyze_workspace(Some(&main_file));
    let diags = state.collect_diagnostics().remove(&uri).unwrap_or_default();
    assert!(diags.iter().all(|d| d["severity"] != 1), "{diags:?}");
}

#[test]
fn lsp_struct_lit_and_module_auto_import() {
    use crate::lsp::WorkspaceState;

    let ws = scratch("lsp-struct-lit-mod-import");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(ws.join("src")).unwrap();
    let std_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("std");
    std::fs::write(
        ws.join("vmm.toml"),
        format!("[package]\nname = \"app\"\nversion = \"0.1.0\"\nentry = \"src/main.vx\"\n\n[dependencies]\nstd = {{ path = {:?} }}\n", std_root.display().to_string()),
    )
    .unwrap();
    let main_file = ws.join("src/main.vx");
    let mut state = WorkspaceState::new();
    state.root_dir = Some(ws.clone());

    let header = "\
module main;

import std.mem.Allocator;
import std.collections.list.List;
import std.collections.pool.Pool;
import std.collections.pool;

pub struct World {
    pub mut Allocator alloc;
    pub Pool<int> entities;
    List<int> stores;
    List<int> behaviours;
}

";

    let complete = |state: &mut WorkspaceState, func: &str, line_in_func: u32, col: u32| -> Vec<serde_json::Value> {
        let src = format!("{header}{func}");
        std::fs::write(&main_file, &src).unwrap();
        state.overlays.insert(main_file.clone(), src);
        state.analyze_workspace(Some(&main_file));
        let header_lines = header.lines().count() as u32;
        state.completion(&main_file, header_lines + line_in_func, col)
    };
    let labels = |items: &[serde_json::Value]| -> Vec<String> {
        items.iter().map(|i| i["label"].as_str().unwrap().to_string()).collect()
    };

    // 1. Empty struct literal: offers all fields.
    let items = complete(&mut state, "pub World create_world(mut Allocator alloc) {\n    return World {\n        \n    };\n}\n", 2, 8);
    let ls = labels(&items);
    for f in ["alloc", "entities", "stores", "behaviours"] {
        assert!(ls.contains(&f.to_string()), "missing field {f} in {ls:?}");
    }

    // 2. Typing a field prefix before `:` (doesn't parse as StructLit yet): still offers fields.
    let items = complete(&mut state, "pub World create_world(mut Allocator alloc) {\n    return World {\n        al\n    };\n}\n", 2, 10);
    let ls = labels(&items);
    for f in ["alloc", "entities", "stores", "behaviours"] {
        assert!(ls.contains(&f.to_string()), "missing field {f} while typing prefix: {ls:?}");
    }

    // 3. After existing fields, typing next field prefix: offers only remaining unused fields.
    let items = complete(
        &mut state,
        "pub World create_world(mut Allocator alloc) {\n    return World {\n        alloc: alloc,\n        entities: pool.create<int>(alloc),\n        beh\n    };\n}\n",
        4,
        11,
    );
    let ls = labels(&items);
    assert!(ls.contains(&"behaviours".to_string()) && ls.contains(&"stores".to_string()), "{ls:?}");
    assert!(!ls.contains(&"alloc".to_string()) && !ls.contains(&"entities".to_string()), "already-used fields should be excluded: {ls:?}");

    // 4. Field-value position (after `:`): falls through to scope + module auto-import (`alloc`, `list`).
    let items = complete(
        &mut state,
        "pub World create_world(mut Allocator alloc) {\n    return World {\n        alloc: al\n    };\n}\n",
        2,
        17,
    );
    let ls = labels(&items);
    assert!(ls.contains(&"alloc".to_string()), "expected local `alloc` in field value pos: {ls:?}");
    assert!(!items.iter().any(|i| i["label"] == "behaviours" && i["kind"] == 5), "must not offer struct fields in value pos: {items:?}");

    // 5. Module auto-import in field-value position: `stores: lis` offers `list` -> `import std.collections.list;`.
    let items = complete(
        &mut state,
        "pub World create_world(mut Allocator alloc) {\n    return World {\n        alloc: alloc,\n        entities: pool.create<int>(alloc),\n        stores: lis\n    };\n}\n",
        4,
        19,
    );
    let list_item = items
        .iter()
        .find(|i| i["label"] == "list" && i["kind"] == 9)
        .unwrap_or_else(|| panic!("expected module auto-import `list` in {items:?}"));
    assert_eq!(list_item["detail"], "import std.collections.list");
    assert_eq!(list_item["additionalTextEdits"][0]["newText"], "import std.collections.list;\n");

    // 6. Quick fix on `list.create<int>(alloc)` without `import std.collections.list;`.
    let broken = format!(
        "{header}pub World create_world(mut Allocator alloc) {{\n    return World {{\n        alloc: alloc,\n        entities: pool.create<int>(alloc),\n        stores: list.create<int>(alloc),\n        behaviours: list.create<int>(alloc),\n    }};\n}}\n"
    );
    std::fs::write(&main_file, &broken).unwrap();
    state.overlays.insert(main_file.clone(), broken);
    state.analyze_workspace(Some(&main_file));
    let uri = crate::lsp::path_to_uri(&main_file);
    let diags = state.collect_diagnostics().remove(&uri).unwrap_or_default();
    assert!(diags.iter().any(|d| d["code"] == "E0425"), "{diags:?}");
    let actions = state.code_actions(&main_file, &json_context(diags));
    let fix = actions
        .iter()
        .find(|a| a["title"] == "Import module `std.collections.list`")
        .unwrap_or_else(|| panic!("expected module import quick fix in {actions:?}"));
    assert_eq!(fix["edit"]["changes"][uri.as_str()][0]["newText"], "import std.collections.list;\n");
}

#[test]
fn unused_import_warning_and_lsp_quick_fix() {
    use crate::lsp::WorkspaceState;

    let ws = scratch("unused-import-warn");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();
    let lib_a = ws.join("a.vx");
    let lib_b = ws.join("b.vx");
    let lib_c = ws.join("c.vx");
    let main_file = ws.join("main.vx");
    std::fs::write(&lib_a, "module a;\npub int one() { return 1; }\npub int two() { return 2; }\n").unwrap();
    std::fs::write(&lib_b, "module b;\npub struct Box { pub int x; }\n").unwrap();
    std::fs::write(&lib_c, "module c;\npub context { int level = 1; }\n").unwrap();

    // Unused module, item, alias, and glob imports warn W0006; used imports, pub imports, and ctx-providing imports do not.
    let src = "\
module main;
import a;
import a.one;
import a.two as second;
import b.*;
import c;
pub import b.Box as ReExportBox;

int main() {
    return ctx.level;
}
";
    std::fs::write(&main_file, src).unwrap();
    let mut state = WorkspaceState::new();
    state.root_dir = Some(ws.clone());
    state.overlays.insert(main_file.clone(), src.to_string());
    state.analyze_workspace(Some(&main_file));
    let uri = crate::lsp::path_to_uri(&main_file);
    let diags = state.collect_diagnostics().remove(&uri).unwrap_or_default();
    let w6: Vec<_> = diags.iter().filter(|d| d["code"] == "W0006").collect();
    assert_eq!(w6.len(), 4, "expected 4 unused-import warnings, got: {diags:?}");
    for d in &w6 {
        assert_eq!(d["severity"], 2);
        assert_eq!(d["tags"], serde_json::json!([1]));
    }
    let actions = state.code_actions(&main_file, &json_context(vec![w6[0].clone()]));
    let rm = actions.iter().find(|a| a["title"] == "Remove unused import").unwrap_or_else(|| panic!("{actions:?}"));
    let edit = &rm["edit"]["changes"][uri.as_str()][0];
    assert_eq!(edit["newText"], "");
    assert_eq!(edit["range"]["start"]["line"], 1);
    assert_eq!(edit["range"]["end"]["line"], 2);

    // Using each import clears W0006.
    let used_src = "\
module main;
import a;
import a.one;
import a.two as second;
import b.*;
import c;

int main() {
    Box bx = Box { x: a.one() + one() + second() + ctx.level };
    return bx.x;
}
";
    state.overlays.insert(main_file.clone(), used_src.to_string());
    state.analyze_workspace(Some(&main_file));
    let diags = state.collect_diagnostics().remove(&uri).unwrap_or_default();
    assert!(diags.is_empty(), "expected no warnings when all imports are used, got: {diags:?}");
}

#[test]
fn associated_functions_end_to_end_diagnostics_and_lsp() {
    use crate::lsp::WorkspaceState;

    let ws = scratch("assoc-funcs");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();

    let lib_file = ws.join("geom.vx");
    let main_file = ws.join("main.vx");
    let lib_src = "\
module geom;

pub struct Vec2 {
    pub int x;
    pub int y;
}

/// Origin vector.
pub Vec2 Vec2.zero() { return Vec2 {}; }
pub Vec2 Vec2.from(int x, int y) { return Vec2 { x: x, y: y }; }
Vec2 Vec2.secret() { return Vec2 { x: 9, y: 9 }; }

pub struct Box<T> {
    pub T value;
}

pub Box<T> Box<T>.create(T value) { return Box<T> { value: value }; }
pub Box<T> Box.of<T>(T value) { return Box<T> { value: value }; }

pub enum Color { Red, Blue }
pub Color Color.default() { return Color.Red; }

pub distinct EntityId u32;
pub EntityId EntityId.invalid() { return 0; }
";
    // Notice: only types are imported (`import geom.Vec2;`, etc.) — no `import geom;` needed!
    let main_src = "\
module main;

import geom.Vec2;
import geom.Box;
import geom.Color;
import geom.EntityId;

int main() {
    Vec2 a = Vec2.zero();
    Vec2 b = Vec2.from(3, 4);
    Box<int> c = Box<int>.create(10);
    Box<int> d = Box.of<int>(20);
    Box<int> e = Box.create(30);
    Color col = Color.default();
    EntityId id = EntityId.invalid();
    assert_eq(a.x + a.y, 0);
    assert_eq(b.x + b.y, 7);
    assert_eq(c.value + d.value + e.value, 60);
    assert(col == Color.Red);
    assert_eq(id, 0);
    return 0;
}
";
    std::fs::write(&lib_file, lib_src).unwrap();
    std::fs::write(&main_file, main_src).unwrap();

    // 1. Compile, strict clang check, and run.
    let read = |p: &Path| std::fs::read_to_string(p).ok();
    let out = crate::driver::compile(&main_file, &read, &[]);
    let c = out.c_code.as_ref().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    assert!(out.diags.list.is_empty(), "expected no warnings/errors:\n{}", out.render_diagnostics(false));
    let (ok, err) = clang_strict(c, "assoc-funcs-strict");
    assert!(ok, "clang rejected C:\n{err}\n{c}");
    assert_eq!(build_and_run(&out, "assoc-funcs-run"), "");

    // 2. Diagnostics: E0593 (wrong module), E0592 (duplicate / enum variant clash), E0424 (self), E0624 (private), E0599 (missing).
    let diag_codes = |src: &str| -> Vec<&'static str> {
        let p = ws.join("bad.vx");
        std::fs::write(&p, src).unwrap();
        crate::driver::compile(&p, &read, &[]).diags.list.iter().map(|d| d.code).collect()
    };
    assert_eq!(diag_codes("module bad;\nimport geom.Vec2;\nVec2 Vec2.extra() { return Vec2 {}; }\nint main() { return 0; }\n"), vec!["E0593"]);
    assert_eq!(diag_codes("module bad;\nstruct S { int x; }\nS S.a() { return S {}; }\nS S.a() { return S {}; }\nint main() { return 0; }\n"), vec!["E0592"]);
    assert_eq!(diag_codes("module bad;\nenum E { A }\nE E.A() { return E.A; }\nint main() { return 0; }\n"), vec!["E0592"]);
    assert_eq!(diag_codes("module bad;\nstruct S { int x; }\nvoid S.f(S* self) {}\nint main() { return 0; }\n"), vec!["E0424"]);
    assert_eq!(diag_codes("module bad;\nimport geom.Vec2;\nint main() { _ = Vec2.secret(); return 0; }\n"), vec!["E0603"]);
    assert_eq!(diag_codes("module bad;\nimport geom.Vec2;\nint main() { _ = Vec2.nope(); return 0; }\n"), vec!["E0599"]);

    // 3. LSP: dot completion on `Vec2.`, `Box<int>.`, `Color.`, and signature help on `Vec2.from(`.
    let mut state = WorkspaceState::new();
    state.root_dir = Some(ws.clone());
    let typing = "module main;\nimport geom.Vec2;\nimport geom.Box;\nimport geom.Color;\nvoid f() {\n    Vec2.\n    Box<int>.\n    Color.\n    Vec2.from(1, \n}\n";
    state.overlays.insert(main_file.clone(), typing.to_string());
    state.analyze_workspace(Some(&main_file));
    let vec_items: Vec<_> = state.completion(&main_file, 5, 9).into_iter().map(|i| i["label"].as_str().unwrap().to_string()).collect();
    assert!(vec_items.contains(&"zero".to_string()) && vec_items.contains(&"from".to_string()), "{vec_items:?}");
    assert!(!vec_items.contains(&"secret".to_string()), "private assoc fn must be hidden: {vec_items:?}");
    let box_items: Vec<_> = state.completion(&main_file, 6, 13).into_iter().map(|i| i["label"].as_str().unwrap().to_string()).collect();
    assert!(box_items.contains(&"create".to_string()) && box_items.contains(&"of".to_string()), "{box_items:?}");
    let col_items: Vec<_> = state.completion(&main_file, 7, 10).into_iter().map(|i| i["label"].as_str().unwrap().to_string()).collect();
    assert!(col_items.contains(&"Red".to_string()) && col_items.contains(&"default".to_string()), "{col_items:?}");
    let sig = state.signature_help(&main_file, 8, 17).expect("expected signature help on Vec2.from(");
    assert_eq!(sig["activeParameter"], 1);
    assert!(sig["signatures"][0]["label"].as_str().unwrap().contains("Vec2.from"), "{sig:?}");
}

fn json_context(diags: Vec<serde_json::Value>) -> serde_json::Value {
    serde_json::json!({ "context": { "diagnostics": diags } })
}

#[test]
fn lsp_ctx_completion() {
    use crate::lsp::WorkspaceState;

    let ws = scratch("lsp-ctx");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();

    let log_file = ws.join("log.vx");
    let log_src = "\
module log;

pub struct Logger { pub int level; }

pub context {
    /// Current log level.
    int level = 1;
    Logger logger = Logger { level: 0 };
}

context {
    int secret = 0;
}
";
    let main_file = ws.join("main.vx");
    let main_src = "\
module main;
import log;

context { int frame = 0; }

int main() {
    return ctx.level;
}
";
    std::fs::write(&log_file, log_src).unwrap();
    std::fs::write(&main_file, main_src).unwrap();
    let mut state = WorkspaceState::new();
    state.root_dir = Some(ws.clone());
    state.overlays.insert(log_file.clone(), log_src.to_string());
    state.overlays.insert(main_file.clone(), main_src.to_string());
    state.analyze_workspace(Some(&main_file));

    let complete = |state: &mut WorkspaceState, body: &str, col: u32| -> Vec<String> {
        let src = format!("module main;\nimport log;\n\ncontext {{ int frame = 0; }}\n\nint main() {{\n{body}\n    return 0;\n}}\n");
        state.overlays.insert(main_file.clone(), src);
        state.analyze_workspace(Some(&main_file));
        state.completion(&main_file, 6, col).iter().map(|i| i["label"].as_str().unwrap().to_string()).collect()
    };

    // `ctx.`: built-in temp, own private field, imported pub fields, module qualifiers; not private ones.
    let labels = complete(&mut state, "    ctx.", 8);
    for want in ["temp", "frame", "level", "logger", "log", "main"] {
        assert!(labels.contains(&want.to_string()), "missing {want} in {labels:?}");
    }
    assert!(!labels.contains(&"secret".to_string()), "{labels:?}");

    // `ctx.log.`: that module's visible fields.
    let labels = complete(&mut state, "    ctx.log.", 12);
    assert!(labels.contains(&"level".to_string()) && labels.contains(&"logger".to_string()), "{labels:?}");
    assert!(!labels.contains(&"secret".to_string()) && !labels.contains(&"frame".to_string()), "{labels:?}");

    // `ctx.logger.` and `ctx.log.logger.`: members of the field type.
    let labels = complete(&mut state, "    ctx.logger.", 15);
    assert!(labels.contains(&"level".to_string()), "{labels:?}");
    let labels = complete(&mut state, "    ctx.log.logger.", 19);
    assert!(labels.contains(&"level".to_string()), "{labels:?}");

    // `ctx.temp.`: Arena members.
    let labels = complete(&mut state, "    ctx.temp.", 13);
    assert!(labels.contains(&"alloc".to_string()), "{labels:?}");

    // Partially typed name still completes.
    let labels = complete(&mut state, "    ctx.lo", 10);
    assert!(labels.contains(&"logger".to_string()), "{labels:?}");
}

#[test]
fn lsp_builtin_member_completion() {
    use crate::lsp::WorkspaceState;

    let ws = scratch("lsp-builtin-members");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();
    let main_file = ws.join("main.vx");
    let mut state = WorkspaceState::new();
    state.root_dir = Some(ws.clone());

    let mut complete = |body: &str, col: u32| -> Vec<String> {
        let src = format!("module main;\n\nint f(string p, int[] xs) {{\n    string str = \"hi\";\n{body}\n    return 0;\n}}\n");
        std::fs::write(&main_file, &src).unwrap();
        state.overlays.insert(main_file.clone(), src);
        state.analyze_workspace(Some(&main_file));
        state.completion(&main_file, 4, col).iter().map(|i| i["label"].as_str().unwrap().to_string()).collect()
    };
    let has_len_ptr = |l: &[String]| l.contains(&"len".to_string()) && l.contains(&"ptr".to_string());

    for (body, col) in [
        ("    str.", 8),
        ("    str.l", 9),
        ("    usize n = str.l", 19),
        ("    usize n = str.len;", 20),
        ("    p.l", 7),
        ("    xs.l", 8),
    ] {
        let labels = complete(body, col);
        assert!(has_len_ptr(&labels), "{body:?}: {labels:?}");
    }
}

#[test]
fn stdlib_prerequisites_package_roots_main_argv_and_generic_mut_slice_coercion() {
    let dir = scratch("prereq");
    let file = dir.join("prereq.vx");
    let src = "\
module main;
import std.os;
import std.sort;

void swap_ends<T>(mut T[] xs) {
    if (xs.len >= 2) {
        T tmp = xs[0];
        xs[0] = xs[xs.len - 1];
        xs[xs.len - 1] = tmp;
    }
}

int main() {
    mut int[4] arr = [40, 10, 30, 20];
    swap_ends(&mut arr);
    sort.sort(&mut arr);
    assert_eq(arr[0], 10);
    assert_eq(arr[3], 40);
    string[] args = os.args();
    assert(args.len >= 1);
    return 0;
}
";
    std::fs::write(&file, src).unwrap();
    let out = compile(&file, &|p| std::fs::read_to_string(p).ok(), &[]);
    let c = out.c_code.as_ref().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    // Prerequisite A: std/src is in package_roots for C compiler include dirs.
    assert!(out.package_roots.iter().any(|p| p.ends_with("std/src")), "{:?}", out.package_roots);
    // Prerequisite B: main takes (int argc, char** argv) and populates vx_argc / vx_argv.
    assert!(c.contains("int main(int argc, char** argv)"), "{c}");
    assert!(c.contains("vx_argc = argc;\n    vx_argv = argv;"), "{c}");
    let (ok, err) = clang_strict_with_includes(c, "prereq-c", &out.package_roots);
    assert!(ok, "clang rejected prereq C:\n{err}");
    let _ = build_and_run(&out, "prereq-run");
}

#[test]
fn vmm_writes_compile_commands_json() {
    use crate::toolchain::CompileCommand;
    use crate::vmm::{build_project, emit_project, new_project, resolve_project_with_cache};

    let ws = scratch("vmm-compile-commands");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();
    let app = ws.join("app");
    new_project(&app, false).unwrap();

    // Add a C header + [c] include_dirs & cflags and a second module so incremental debug emits multiple units.
    std::fs::create_dir_all(app.join("include")).unwrap();
    std::fs::write(app.join("include/myhdr.h"), "#pragma once\nstatic inline int my_add(int a) { return a + MY_DELTA; }\n").unwrap();
    std::fs::write(
        app.join("vmm.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\n\n[c]\ninclude_dirs = [\"include\"]\ncflags = [\"-DMY_DELTA=5\"]\n",
    )
    .unwrap();
    std::fs::write(app.join("src/helper.vx"), "module app.helper;\n@c_import(\"myhdr.h\") as h;\npub int bump(int x) { return h.my_add(x); }\n").unwrap();
    std::fs::write(
        app.join("src/main.vx"),
        "module main;\nimport app.helper;\nint main() { return helper.bump(1) - 6; }\ntest \"ok\" { assert_eq(helper.bump(1), 6); }\n",
    )
    .unwrap();

    let cache = ws.join("cache");
    let proj = resolve_project_with_cache(&app, false, &cache).unwrap();

    // 1. Debug incremental build -> target/compile_commands.json has entries for the split units.
    let dbg = build_project(&proj, false, false).unwrap();
    let db = app.join("target/compile_commands.json");
    assert!(db.is_file(), "expected {}", db.display());
    let entries: Vec<CompileCommand> = serde_json::from_str(&std::fs::read_to_string(&db).unwrap()).unwrap();
    assert!(entries.iter().any(|e| e.file.ends_with("/target/debug/build/main.c")));
    assert!(entries.iter().any(|e| e.file.ends_with("/target/debug/build/app_helper.c")));
    assert!(entries.iter().all(|e| e.arguments.contains(&"-std=c23".to_string()) && e.arguments.contains(&"-DMY_DELTA=5".to_string())));

    // 2. Release build and test build merge into the same database without dropping debug units.
    let rel = build_project(&proj, true, false).unwrap();
    let tst = build_project(&proj, false, true).unwrap();
    let emitted = emit_project(&proj, false, false, false).unwrap().unwrap();
    let entries: Vec<CompileCommand> = serde_json::from_str(&std::fs::read_to_string(&db).unwrap()).unwrap();
    assert!(entries.iter().any(|e| e.file.ends_with("/target/debug/build/main.c")));
    // Release builds are split too: `rel.c_file` is the build directory of the units.
    assert!(entries.iter().any(|e| Path::new(&e.file) == std::path::absolute(rel.c_file.join("main.c")).unwrap()));
    assert!(entries.iter().any(|e| e.file.ends_with("/target/release/build/app_helper.c")));
    assert!(entries.iter().any(|e| Path::new(&e.file) == std::path::absolute(&tst.c_file).unwrap()));
    assert!(entries.iter().any(|e| Path::new(&e.file) == std::path::absolute(&emitted).unwrap()));

    // 3. If clangd is available, verify it checks a generated unit with 0 errors using target/compile_commands.json.
    if crate::toolchain::which("clangd").is_some() {
        let unit = dbg.c_file.join("app_helper.c");
        let out = Command::new("clangd").arg(format!("--check={}", unit.display())).output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success() && stderr.contains("0 errors"), "clangd check failed:\n{stderr}");
    }
}

#[test]
fn version_cfg_keys_and_vmm_version_requirement() {
    use crate::version::{SemVer, VERSION};
    use crate::vmm::Manifest;

    let cur = SemVer::current();
    let src = format!(
        "\
module main;

@if(vex.version == \"{VERSION}\" && vex.major == {} && vex.minor == {} && vex.patch >= {})
int active_ver() {{ return 42; }}

int main() {{
    return active_ver() - 42;
}}
",
        cur.major, cur.minor, cur.patch
    );
    let out = compile_str("ver_test.vx", &src);
    assert!(out.c_code.is_some(), "{}", out.render_diagnostics(false));

    // vmm.toml `vex = ">=..."` requirement check
    let ok_toml = format!("[package]\nname = \"app\"\nvex = \">={VERSION}\"\n");
    assert!(Manifest::parse(&ok_toml, Path::new("vmm.toml")).is_ok());

    let future_toml = "[package]\nname = \"app\"\nvex = \">=99.0.0\"\n";
    let err = Manifest::parse(future_toml, Path::new("vmm.toml")).unwrap_err();
    assert!(err.contains("requires Vex compiler `>=99.0.0`"), "{err}");
}

// ---- Custom module kinds (spec/20-module-kinds.md) ----

/// Compiles in-memory `src` as `name`; everything else (std, emitters) is read from disk.
fn compile_with_std(name: &str, src: &str) -> Output {
    let owned = src.to_string();
    let entry = PathBuf::from(name);
    let read = move |p: &Path| if p == entry.as_path() { Some(owned.clone()) } else { std::fs::read_to_string(p).ok() };
    compile(Path::new(name), &read, &[])
}

const CLIB_SRC: &str = r#"/// Vector math for C callers.
clib module mylib;

/// A 2D vector.
pub struct Vec2 { pub f32 x; pub f32 y; }
pub enum Mode { Fast, Precise = 4 }
struct Hidden { int n; }

/// Adds two vectors.
pub Vec2 add(Vec2 a, Vec2 b) { return Vec2 { x: a.x + b.x, y: a.y + b.y }; }
@c_name("mylib_version") pub int version_number() { return 3; }
pub usize name_len(string s) { return s.len; }
pub int hidden_value(Hidden* h) { return h.n; }
pub Mode best() { return Mode.Precise; }
pub mut int counter = 0;
int helper() { return 1; }
"#;

#[test]
fn clib_module_emits_a_c_header_that_c_code_links_against() {
    let out = compile_with_std("mylib.vx", CLIB_SRC);
    let c = out.c_code.clone().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    let (ok, err) = clang_strict(&c, "clib_c");
    assert!(ok, "{err}");
    // `@c_name` renames the symbol in the emitted C as well.
    assert!(c.contains("int32_t mylib_version(void)"), "{c}");
    let header = out.kind_files.iter().find(|(p, _)| p == "mylib.h").map(|(_, h)| h.clone()).expect("mylib.h");
    for want in [
        "typedef struct mylib_Vec2 {\n    float x;\n    float y;\n} mylib_Vec2;",
        "mylib_Vec2 mylib_add(mylib_Vec2 a, mylib_Vec2 b);",
        "int32_t mylib_version(void);",
        "size_t mylib_name_len(vx_string s);",
        "typedef struct mylib_Hidden mylib_Hidden;",
        "int32_t mylib_hidden_value(const mylib_Hidden* h);",
        "mylib_Mode_Precise = 4,",
        "extern int32_t mylib_counter;",
        " * Adds two vectors.",
    ] {
        assert!(header.contains(want), "missing `{want}` in:\n{header}");
    }
    assert!(!header.contains("helper"), "private functions are not exported:\n{header}");

    // Link the Vex C with a C11 program that only sees the header.
    let dir = scratch("clib_link");
    std::fs::write(dir.join("mylib.c"), &c).unwrap();
    std::fs::write(dir.join("mylib.h"), &header).unwrap();
    std::fs::write(
        dir.join("main.c"),
        "#include <stdio.h>\n#include \"mylib.h\"\nint main(void) {\n    mylib_Vec2 a = { 1, 2 }, b = { 3, 4 };\n    mylib_Vec2 c = mylib_add(a, b);\n    vx_string s = { (const uint8_t*)\"hello\", 5 };\n    mylib_counter = 7;\n    printf(\"%g %g v%d %zu %d %d\\n\", c.x, c.y, mylib_version(), mylib_name_len(s), mylib_counter, mylib_best() == mylib_Mode_Precise);\n    return 0;\n}\n",
    )
    .unwrap();
    let lib_o = dir.join("mylib.o");
    let st = Command::new("clang").args(["-std=c23", "-c"]).arg(dir.join("mylib.c")).arg("-o").arg(&lib_o).status().unwrap();
    assert!(st.success());
    let exe = dir.join("demo");
    let st = Command::new("clang")
        .args(["-std=c11", "-Wall", "-Wextra", "-pedantic", "-Werror"])
        .arg(dir.join("main.c"))
        .arg(&lib_o)
        .arg("-o")
        .arg(&exe)
        .args(if cfg!(target_os = "linux") { &["-lm"][..] } else { &[] })
        .status()
        .unwrap();
    assert!(st.success());
    let run = Command::new(&exe).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&run.stdout), "4 6 v3 5 7 1\n");
}

#[test]
fn clib_module_rejects_signatures_without_a_c_layout() {
    let out = compile_with_std(
        "badlib.vx",
        "clib module badlib;\nenum Shape { Circle { f32 r }, Dot }\npub int sum(int[] xs) { return 0; }\npub Shape make() { return Shape.Dot; }\n",
    );
    let msgs: Vec<String> = out.diags.list.iter().filter(|d| d.code == "E0953").map(|d| d.message.clone()).collect();
    assert_eq!(msgs.len(), 2, "{}", out.render_diagnostics(false));
    assert!(msgs[0].contains("is a slice"), "{msgs:?}");
    assert!(msgs[1].contains("private enum") || msgs[1].contains("tagged union"), "{msgs:?}");
    assert!(out.c_code.is_none());
}

#[test]
fn unknown_module_kind_is_e0950() {
    let out = compile_with_std("x.vx", "shader module x;\nint main() { return 0; }\n");
    assert_eq!(codes_of(&out), vec!["E0950"]);
    assert!(out.diags.list[0].help.as_deref().unwrap_or("").contains("`clib`"));
}

#[test]
fn gc_module_rejects_unsafe_features() {
    let src = r#"gc module app;
@c_import("stdlib.h") as c;
import std.mem.arena_allocator;
struct P { int x; }
int main() {
    mut P p = P {};
    P* q = &p;
    usize addr = q as usize;
    mut u8* raw = q as mut u8*;
    mut u8[] bytes = @slice(raw, 4);
    mut Arena a = Arena.create(64);
    ctx.allocator = ctx.allocator;
    mut arena_allocator.ArenaAllocator aa = arena_allocator.ArenaAllocator { child: ctx.allocator };
    return 0;
}
"#;
    let out = compile_with_std("app.vx", src);
    let msgs: Vec<String> = out.diags.list.iter().map(|d| format!("{} {}", d.code, d.message)).collect();
    let has = |s: &str| msgs.iter().any(|m| m.starts_with("E0952") && m.contains(s));
    assert!(has("`@c_import`"), "{msgs:#?}");
    assert!(has("a pointer cast"), "{msgs:#?}");
    assert!(has("`@slice`"), "{msgs:#?}");
    assert!(has("`Arena`"), "{msgs:#?}");
    assert!(has("assigning a `ctx` field"), "{msgs:#?}");
    assert!(has("`std.mem.arena_allocator.ArenaAllocator`"), "{msgs:#?}");
    assert!(out.c_code.is_none());

    let threads = compile_with_std("t.vx", "gc module t;\nint work(int x) { return x; }\nint main() { scope { var j = spawn work(1); _ = j.wait(); } return 0; }\n");
    let c = codes_of(&threads);
    assert!(c.contains(&"E0955") && c.contains(&"E0952"), "{}", threads.render_diagnostics(false));
}

#[test]
fn safe_module_rejects_forged_pointers_and_untracked_arenas() {
    let src = r#"safe module app;
@c_import("string.h") as cstr;
@c_import("math.h") as cm;
import std.mem.fixed_buffer_allocator;
struct Holder { Arena a; }
void use_arena(mut Arena* a) {}
int main() {
    int x = 5;
    int* p = &x;
    usize addr = p as usize;
    u64* q = p as u64*;
    int[] s = @slice(p, 100);
    usize n = cstr.strlen("hi");
    f64 r = cm.sqrt(2.0);
    mut Arena a = Arena.create(64);
    defer a.destroy();
    int* ok = a.alloc<int>();
    a.reset();
    a = Arena.create(32);
    Arena copy = a;
    use_arena(&mut a);
    int* t = ctx.temp.alloc<int>();
    ctx.allocator = ctx.allocator;
    mut u8[16] buf = [];
    var fb = fixed_buffer_allocator.FixedBufferAllocator { buffer: &mut buf };
    return 0;
}
"#;
    let out = compile_with_std("app.vx", src);
    let errs: Vec<(usize, String)> = out
        .diags
        .list
        .iter()
        .filter(|d| d.code == "E0952")
        .map(|d| (src[..d.primary.start as usize].lines().count(), d.message.clone()))
        .collect();
    let on = |line: usize, s: &str| errs.iter().any(|(l, m)| *l == line && m.contains(s));
    assert!(on(5, "an `Arena` that is not a local variable"), "{errs:#?}");
    assert!(on(6, "an `Arena` that is not a local variable"), "{errs:#?}");
    assert!(on(11, "a pointer cast"), "{errs:#?}");
    assert!(on(12, "`@slice`"), "{errs:#?}");
    assert!(on(13, "calling C"), "{errs:#?}");
    assert!(on(20, "copying an `Arena`"), "{errs:#?}");
    assert!(on(21, "copying an `Arena`"), "{errs:#?}");
    assert!(on(22, "`ctx.temp`") && errs.iter().filter(|(l, _)| *l == 22).count() == 1, "{errs:#?}");
    assert!(on(23, "assigning a `ctx` field"), "{errs:#?}");
    assert!(on(25, "fixed_buffer_allocator"), "{errs:#?}");
    let thr = compile_with_std(
        "t.vx",
        "safe module t;\nimport std.thread;\nvoid run(mut void* p) {}\nvoid f() { mut int c = 0; mut thread.Thread t = thread.spawn(ctx.allocator, run, &mut c).unwrap(); t.detach(); }\nint main() { scope { spawn f(); } return 0; }\n",
    );
    let msgs: Vec<&str> = thr.diags.list.iter().filter(|d| d.code == "E0952").map(|d| d.message.as_str()).collect();
    assert!(msgs.iter().any(|m| m.contains("`std.thread.spawn`")), "{msgs:?}");
    assert!(!msgs.iter().any(|m| m.contains("`spawn`") && !m.contains("std.thread")), "language threads stay allowed: {msgs:?}");
    // Allowed: pointer -> integer, plain-data C calls, a local arena through its own methods.
    for line in [2, 3, 10, 14, 15, 16, 17, 18, 19, 24] {
        assert!(!errs.iter().any(|(l, _)| *l == line), "line {line} should be allowed: {errs:#?}");
    }
    assert!(out.c_code.is_none());
}

#[test]
fn safe_module_runs_with_byte_views() {
    let src = r#"safe module app;
import std.mem;
import std.fmt;
@c_import("math.h") as cm;

struct Vertex { f32 x; f32 y; }

int main() {
    mut Arena a = Arena.create(256);
    defer a.destroy();
    mut Vertex* v = a.alloc<Vertex>();
    v.y = 4.0;
    Vertex[2] vs = [Vertex { x: 1, y: 2 }, *v];
    u8[] raw = mem.cast_slice<Vertex, u8>(vs);
    f32[] fs = mem.cast_slice<u8, f32>(raw);
    mut u32 word = 0;
    mut u8[] wb = mem.bytes_of_mut(&mut word);
    wb[0] = 7;
    fmt.println("{} {} {} {}", [fmt.u(raw.len as u64), fmt.f(fs[3] as f64), fmt.u(word as u64), fmt.f(cm.sqrt(16.0))]);
    return 0;
}

test "cast_slice checks the length" should_panic("cast_slice") {
    u8[3] odd = [1, 2, 3];
    _ = mem.cast_slice<u8, u16>(odd);
}
"#;
    let out = compile_with_std("app.vx", src);
    let c = out.c_code.clone().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    let (ok, err) = clang_strict_with_includes(&c, "safe_c", &out.package_roots);
    assert!(ok, "{err}");
    assert_eq!(build_and_run(&out, "safe_run"), "16 4 7 4\n");
    let bad = compile_with_std("b.vx", "module b;\nimport std.mem;\nstruct P { int* p; }\nvoid f(P[] ps) { u8[] b = mem.cast_slice<P, u8>(ps); }\nint main() { return 0; }\n");
    assert_eq!(codes_of(&bad), vec!["E0830"], "{}", bad.render_diagnostics(false));
}

#[test]
fn checked_heap_poisons_and_catches_bad_frees() {
    let src = r#"module m;
import std.mem;
import std.mem.heap_allocator.HeapAllocator;

struct Node { u64 value; Node? next; }

void release(mut Node* n) { mem.destroy(ctx.allocator, n); }

test "fresh blocks are filled and data survives realloc" {
    mut u8[] xs = mem.alloc_slice<u8>(ctx.allocator, 4).expect("oom");
    assert_eq(xs[0], 0xcd);
    xs[0] = 1;
    xs = mem.realloc_slice(ctx.allocator, xs, 64).expect("oom");
    assert_eq(xs[0], 1);
    mut u8[] big = mem.alloc_slice<u8>(ctx.allocator, 8).expect("oom");
    mem.free_slice(ctx.allocator, big);
    mem.free_slice(ctx.allocator, xs);
    mut HeapAllocator heap = HeapAllocator {};
    mut u8[] aligned = heap.alloc(100, 64).expect("oom");
    assert_eq((aligned.ptr as usize) % 64, 0);
    heap.free(aligned, 64);
}

test "a freed block is poisoned" {
    mut Node* n = mem.create<Node>(ctx.allocator).expect("oom");
    n.value = 7;
    Node* stale = n;
    release(n);
    assert_eq(stale.value, 0xdededededededede);
}

test "double free" should_panic("double free") {
    mut Node* n = mem.create<Node>(ctx.allocator).expect("oom");
    release(n);
    release(n);
}

test "wrong size" should_panic("size differs") {
    mut HeapAllocator heap = HeapAllocator {};
    mut u8[] xs = heap.alloc(16, 1).expect("oom");
    heap.free(@slice(xs.ptr, 8), 1);
}
"#;
    let owned = src.to_string();
    let read = move |p: &Path| if p == Path::new("m.vx") { Some(owned.clone()) } else { std::fs::read_to_string(p).ok() };
    let cfg = crate::driver::CompileConfig { test_mode: true, defines: vec![("VEX_CHECKED_HEAP".into(), "1".into())], ..Default::default() };
    let out = crate::driver::compile_project(Path::new("m.vx"), &read, &cfg);
    let c = out.c_code.clone().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    assert!(c.contains("vx_checked_heap_alloc"), "the define should select the checked heap");
    let (ok, err) = clang_strict_with_includes(&c, "checked_heap_c", &out.package_roots);
    assert!(ok, "{err}");
    let stdout = build_and_run(&out, "checked_heap_run");
    assert!(stdout.contains("4 passed; 0 failed"), "{stdout}");
}

#[test]
fn gc_module_collects_garbage_and_keeps_live_data() {
    let src = r#"gc module app;
import std.fmt;
import std.collections.list;
import std.collections.list.List;

struct Node { int value; Node? next; }

Node? push(Node? head, int v) { return gc.new(Node { value: v, next: head }); }

int main() {
    Node? mut keep = null;
    for (i in 0..100) { keep = push(keep, i); }
    mut List<Node*> held = list.create<Node*>(ctx.allocator);
    for (round in 0..100) {
        Node? mut tmp = null;
        for (i in 0..1000) { tmp = push(tmp, i); }
        if (Node* n = tmp) { _ = held.push(n); }
    }
    gc.collect();
    mut int total = 0;
    Node? mut cur = keep;
    while (true) {
        if (Node* n = cur) { total += n.value; cur = n.next; } else { break; }
    }
    mut int heads = 0;
    for (n in held.items()) { heads += n.value; }
    var st = gc.stats();
    fmt.println("{} {} {}", [fmt.i(total as i64), fmt.i(heads as i64), fmt.b(st.collections > 1)]);
    return 0;
}
"#;
    let out = compile_with_std("app.vx", src);
    let c = out.c_code.clone().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    // The `gc` kind defines VEX_GC: the default heap allocator is garbage collected.
    assert!(c.contains("std_gc_alloc_bytes"), "HeapAllocator should use the GC heap");
    let (ok, err) = clang_strict_with_includes(&c, "gc_c", &out.package_roots);
    assert!(ok, "{err}");
    assert_eq!(build_and_run(&out, "gc_run"), "4950 99900 true\n");
}

#[test]
fn vmm_library_package_builds_a_static_lib_and_clib_header() {
    let root = scratch("clib_pkg");
    let _ = std::fs::remove_dir_all(root.join("target"));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("vmm.toml"), "[package]\nname = \"mylib\"\nversion = \"0.1.0\"\nentry = \"src/lib.vx\"\n").unwrap();
    std::fs::write(root.join("src/lib.vx"), "module mylib_pkg;\n").unwrap();
    std::fs::write(root.join("src/mylib.vx"), CLIB_SRC).unwrap();
    let proj = crate::vmm::resolve_project_with_cache(&root, false, &root.join("cache")).unwrap();
    let art = crate::vmm::build_project(&proj, false, false).unwrap();
    assert!(art.exe_file.ends_with("libmylib.a"), "{}", art.exe_file.display());
    assert!(art.exe_file.is_file());
    let dir = art.exe_file.parent().unwrap();
    assert!(std::fs::read_to_string(dir.join("mylib.h")).unwrap().contains("mylib_add"));
}

#[test]
fn compute_module_rejects_disallowed_features() {
    let src = r#"compute module bad;
@c_import("stdlib.h") as c;
int rec(int n) { if (n <= 0) return 0; return rec(n - 1); }
@compute.kernel
pub int bad_ret(u8[] data) {
    mut Arena a = Arena.create(64);
    _ = ctx.temp;
    return rec(1);
}
"#;
    let out = compile_with_std("bad.vx", src);
    let msgs: Vec<String> = out.diags.list.iter().map(|d| format!("{} {}", d.code, d.message)).collect();
    assert!(msgs.iter().any(|m| m.starts_with("E0952") && m.contains("@c_import")), "{msgs:#?}");
    assert!(msgs.iter().any(|m| m.starts_with("E0952") && m.contains("Arena")), "{msgs:#?}");
    assert!(msgs.iter().any(|m| m.starts_with("E0952") && m.contains("ctx")), "{msgs:#?}");
    assert!(msgs.iter().any(|m| m.starts_with("E0952") && m.contains("recursion")), "{msgs:#?}");
    assert!(out.c_code.is_none());

    let bad_k = r#"compute module badk;
@compute.kernel
pub int non_void(u8[] data) { return 0; }
"#;
    let out2 = compile_with_std("badk.vx", bad_k);
    assert!(out2.diags.list.iter().any(|d| d.code == "E0953" && d.message.contains("void")), "{}", out2.render_diagnostics(false));
}

#[test]
fn compute_module_generates_opencl_and_cuda_and_runs() {
    let kernel_src = r#"compute module vadd;

pub struct Pair {
    pub i32 a;
    pub i32 b;
}

i32 combine(Pair p) {
    return p.a + p.b;
}

@compute.kernel
pub void sum_pairs(Pair[] pairs, mut i32[] out, mut i32[] total) {
    usize i = compute.global_id(0);
    if (i < pairs.len) {
        i32 v = combine(pairs[i]);
        out[i] = v;
        _ = compute.atomic_add_i32(&mut total[0], v);
    }
}
"#;
    let main_src = r#"module main;
import std.compute;
import std.fmt;
import vadd;

int main() {
    var opened = compute.open();
    if (opened.is_err()) {
        fmt.println("NO_GPU: {}", [fmt.s(opened.unwrap_err())]);
        return 0;
    }
    mut compute.Device dev = opened.unwrap();
    defer dev.destroy();

    var loaded = dev.load("vadd");
    if (loaded.is_err()) {
        fmt.println("NO_GPU: {}", [fmt.s(loaded.unwrap_err())]);
        return 0;
    }
    mut compute.Program prog = loaded.unwrap();
    defer prog.destroy();

    vadd.Pair[4] host_in = [
        vadd.Pair { a: 1, b: 10 },
        vadd.Pair { a: 2, b: 20 },
        vadd.Pair { a: 3, b: 30 },
        vadd.Pair { a: 4, b: 40 },
    ];
    mut i32[4] host_out = [0, 0, 0, 0];
    mut i32[1] host_total = [0];

    mut compute.Buffer<vadd.Pair> d_in = dev.alloc_from<vadd.Pair>(host_in).expect("d_in");
    defer d_in.destroy();
    mut compute.Buffer<i32> d_out = dev.alloc<i32>(4).expect("d_out");
    defer d_out.destroy();
    mut compute.Buffer<i32> d_total = dev.alloc_from<i32>(host_total).expect("d_total");
    defer d_total.destroy();

    mut compute.Kernel k = prog.get_kernel("sum_pairs").expect("kernel");
    defer k.destroy();
    k.reset_args();
    k.push_buf(&d_in);
    k.push_buf(&d_out);
    k.push_buf(&d_total);
    _ = k.dispatch(4, 64).expect("dispatch");

    _ = d_out.read_into(host_out[0..4]).expect("read out");
    _ = d_total.read_into(host_total[0..1]).expect("read total");
    fmt.println("{} {} {} {} {} {}", [
        fmt.s(dev.backend_name()),
        fmt.i(host_out[0] as i64),
        fmt.i(host_out[1] as i64),
        fmt.i(host_out[2] as i64),
        fmt.i(host_out[3] as i64),
        fmt.i(host_total[0] as i64),
    ]);
    return 0;
}
"#;
    for (backend, ext, marker) in [("opencl", "vadd.cl", "__kernel void sum_pairs"), ("cuda", "vadd.cu", "extern \"C\" __global__ void sum_pairs")] {
        let root = scratch(&format!("compute_{backend}"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(
            root.join("vmm.toml"),
            format!("[package]\nname = \"comp\"\nversion = \"0.1.0\"\n\n[compute]\nbackend = \"{backend}\"\n"),
        )
        .unwrap();
        std::fs::write(root.join("src/vadd.vx"), kernel_src).unwrap();
        std::fs::write(root.join("src/main.vx"), main_src).unwrap();

        let proj = crate::vmm::resolve_project_with_cache(&root, false, &root.join("cache")).unwrap();
        let cfg = crate::driver::CompileConfig {
            package_roots: proj.package_roots.clone(),
            defines: proj.defines.clone(),
            ..Default::default()
        };
        let out = crate::driver::compile_project(&proj.entry_file, &|p| std::fs::read_to_string(p).ok(), &cfg);
        let c = out.c_code.clone().unwrap_or_else(|| panic!("{backend} compile failed:\n{}", out.render_diagnostics(false)));
        let gen_file = out.kind_files.iter().find(|(n, _)| n == ext).unwrap_or_else(|| panic!("missing {ext} in {:?}", out.kind_files));
        assert!(gen_file.1.contains(marker), "generated {ext}:\n{}", gen_file.1);
        let (ok, err) = clang_strict_with_includes(&c, &format!("compute_{backend}_c"), &out.package_roots);
        assert!(ok, "clang_strict failed for {backend}:\n{err}");

        let stdout = build_and_run(&out, &format!("compute_{backend}_run"));
        if !stdout.starts_with("NO_GPU:") {
            assert_eq!(stdout, format!("{backend} 11 22 33 44 110\n"));
        }
    }
}

// ---- Language reference (`spec/`), `vex doc` and doc tests ----

/// Every ```vex block of the language reference compiles (a block without a `module` line gets
/// `module example;`); `compile_fail [CODE...]` blocks must fail (with those codes), `ignore` ones are
/// skipped. Hidden `# ` lines are part of the program.
#[test]
fn spec_examples_compile() {
    use crate::doc::markdown::{code_blocks, unhide};
    let mut failures = Vec::new();
    let mut checked = 0;
    for ch in crate::doc::spec::CHAPTERS {
        for (i, b) in code_blocks(ch.markdown).iter().enumerate() {
            let flags = b.flags();
            if b.lang() != "vex" || flags.contains(&"ignore") {
                continue;
            }
            let code: String = b.code.lines().map(|l| format!("{}\n", unhide(l))).collect();
            let first = code.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("//"));
            let has_module = first.is_some_and(|l| l.starts_with("module ") || l.split_whitespace().nth(1) == Some("module"));
            let src = if has_module { code } else { format!("module example;\n{code}") };
            let entry = PathBuf::from("example.vx");
            let read = |p: &Path| if p == entry.as_path() { Some(src.clone()) } else { std::fs::read_to_string(p).ok() };
            let out = compile(&entry, &read, &[]);
            let got: Vec<&str> = out.diags.list.iter().filter(|d| d.severity == crate::diagnostics::Severity::Error).map(|d| d.code).collect();
            let expect_fail = flags.contains(&"compile_fail");
            let wanted: Vec<&&str> = flags.iter().filter(|f| f.starts_with('E')).collect();
            let ok = if expect_fail { !got.is_empty() && wanted.iter().all(|w| got.contains(w)) } else { got.is_empty() };
            if !ok {
                failures.push(format!("--- {} block {} ({}):\n{src}\n{}", ch.file, i + 1, if expect_fail { format!("expected errors {wanted:?}, got {got:?}") } else { "should compile".into() }, out.render_diagnostics(false)));
            }
            checked += 1;
        }
    }
    assert!(checked >= 30, "only {checked} spec examples found");
    assert!(failures.is_empty(), "{} of {checked} spec examples are wrong:\n{}", failures.len(), failures.join("\n"));
}

/// `spec::CHAPTERS` lists exactly the files in `spec/`, each starting with a `# ` title.
#[test]
fn spec_chapters_are_listed() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("spec");
    let mut files: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|f| f.ends_with(".md")).collect();
    files.sort();
    let listed: Vec<&str> = crate::doc::spec::CHAPTERS.iter().map(|c| c.file).collect();
    assert_eq!(files, listed);
    for c in crate::doc::spec::CHAPTERS {
        assert!(c.markdown.starts_with("# "), "{} must start with a `# ` title", c.file);
    }
}

/// Every `spec:` link in the reference and in std's doc comments names an existing chapter or section.
#[test]
fn spec_links_resolve() {
    use crate::doc::spec::{CHAPTERS, spec_anchor};
    let mut anchors = std::collections::HashSet::new();
    for ch in CHAPTERS {
        anchors.insert(spec_anchor(ch.slug));
        let (_, headings) = crate::doc::markdown::render_page(ch.markdown, &|_| None, &spec_anchor(ch.slug));
        anchors.extend(headings.into_iter().map(|(_, a, _)| a));
    }
    let mut texts: Vec<(String, String)> = CHAPTERS.iter().map(|c| (c.file.to_string(), c.markdown.to_string())).collect();
    for f in crate::doc::collect_vx_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("std")) {
        texts.push((f.display().to_string(), std::fs::read_to_string(&f).unwrap()));
    }
    let mut broken = Vec::new();
    for (file, text) in &texts {
        for (i, _) in text.match_indices("](spec:") {
            let rest = &text[i + 7..];
            let target = &rest[..rest.find(')').unwrap_or(rest.len())];
            if !target.contains('<') && !anchors.contains(&format!("spec:{target}")) {
                broken.push(format!("{file}: spec:{target}"));
            }
        }
    }
    assert!(broken.is_empty(), "broken spec links:\n{}", broken.join("\n"));
}

/// Every ```vex block in `tutorial/` compiles (and `main()` blocks run with exit 0); `compile_fail`
/// blocks fail with the listed codes; `ignore` blocks are skipped.
#[test]
fn tutorial_examples_compile_and_run() {
    use crate::doc::markdown::{code_blocks, unhide};
    let mut failures = Vec::new();
    let mut checked = 0;
    let mut ran = 0;
    for lesson in crate::doc::tutorial::LESSONS {
        for (i, b) in code_blocks(lesson.markdown).iter().enumerate() {
            let flags = b.flags();
            if b.lang() != "vex" || flags.contains(&"ignore") {
                continue;
            }
            let code: String = b.code.lines().map(|l| format!("{}\n", unhide(l))).collect();
            let first = code.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("//"));
            let has_module = first.is_some_and(|l| l.starts_with("module ") || l.split_whitespace().nth(1) == Some("module"));
            let src = if has_module { code } else { format!("module example;\n{code}") };
            let entry = PathBuf::from("example.vx");
            let read = |p: &Path| if p == entry.as_path() { Some(src.clone()) } else { std::fs::read_to_string(p).ok() };
            let out = compile(&entry, &read, &[]);
            let got: Vec<&str> = out.diags.list.iter().filter(|d| d.severity == crate::diagnostics::Severity::Error).map(|d| d.code).collect();
            let expect_fail = flags.contains(&"compile_fail");
            let wanted: Vec<&&str> = flags.iter().filter(|f| f.starts_with('E')).collect();
            let ok = if expect_fail { !got.is_empty() && wanted.iter().all(|w| got.contains(w)) } else { got.is_empty() };
            if !ok {
                failures.push(format!("--- {} block {} ({}):\n{src}\n{}", lesson.file, i + 1, if expect_fail { format!("expected errors {wanted:?}, got {got:?}") } else { "should compile".into() }, out.render_diagnostics(false)));
            } else if !expect_fail && !flags.contains(&"no_run") && src.contains("int main(") {
                let dir = scratch(&format!("tut_{}_{}", lesson.slug, i + 1));
                let c_file = dir.join("prog.c");
                let exe = dir.join("prog");
                std::fs::write(&c_file, out.c_code.as_ref().unwrap()).unwrap();
                let mut cmd = Command::new("clang");
                cmd.args(["-std=c23", "-o"]).arg(&exe);
                for inc in &out.package_roots {
                    cmd.arg("-I").arg(inc);
                }
                if cfg!(target_os = "linux") {
                    cmd.args(["-lm", "-pthread"]);
                }
                let build = cmd.arg(&c_file).output().unwrap();
                if !build.status.success() {
                    failures.push(format!("--- {} block {} (C build failed):\n{}", lesson.file, i + 1, String::from_utf8_lossy(&build.stderr)));
                } else {
                    let run = Command::new(&exe).output().unwrap();
                    if !run.status.success() {
                        failures.push(format!("--- {} block {} (exit {:?}):\n{}", lesson.file, i + 1, run.status.code(), String::from_utf8_lossy(&run.stderr)));
                    }
                    ran += 1;
                }
            }
            checked += 1;
        }
    }
    assert!(checked >= 20, "only {checked} tutorial examples found");
    assert!(ran >= 15, "only {ran} tutorial examples ran");
    assert!(failures.is_empty(), "{} of {checked} tutorial examples failed:\n{}", failures.len(), failures.join("\n"));
}

/// `tutorial::LESSONS` lists exactly the files in `tutorial/`, each starting with a `# ` title.
#[test]
fn tutorial_lessons_are_listed() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tutorial");
    let mut files: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|f| f.ends_with(".md")).collect();
    files.sort();
    let listed: Vec<&str> = crate::doc::tutorial::LESSONS.iter().map(|l| l.file).collect();
    assert_eq!(files, listed);
    for l in crate::doc::tutorial::LESSONS {
        assert!(l.markdown.starts_with("# "), "{} must start with a `# ` title", l.file);
    }
}

/// Every `tutorial:` and `spec:` link in `tutorial/` resolves to an existing lesson, chapter or section.
#[test]
fn tutorial_links_resolve() {
    use crate::doc::spec::{CHAPTERS, spec_anchor};
    use crate::doc::tutorial::{LESSONS, tutorial_anchor};
    let mut anchors = std::collections::HashSet::new();
    for ch in CHAPTERS {
        anchors.insert(spec_anchor(ch.slug));
        let (_, headings) = crate::doc::markdown::render_page(ch.markdown, &|_| None, &spec_anchor(ch.slug));
        anchors.extend(headings.into_iter().map(|(_, a, _)| a));
    }
    for l in LESSONS {
        anchors.insert(tutorial_anchor(l.slug));
        let (_, headings) = crate::doc::markdown::render_page(l.markdown, &|_| None, &tutorial_anchor(l.slug));
        anchors.extend(headings.into_iter().map(|(_, a, _)| a));
    }
    let mut broken = Vec::new();
    for l in LESSONS {
        for (scheme, prefix) in [("spec:", "](spec:"), ("tutorial:", "](tutorial:")] {
            for (i, _) in l.markdown.match_indices(prefix) {
                let rest = &l.markdown[i + prefix.len()..];
                let target = &rest[..rest.find(')').unwrap_or(rest.len())];
                if !target.contains('<') && !anchors.contains(&format!("{scheme}{target}")) {
                    broken.push(format!("{}: {scheme}{target}", l.file));
                }
            }
        }
    }
    assert!(broken.is_empty(), "broken tutorial links:\n{}", broken.join("\n"));
}

const DOC_SRC: &str = r#"/// Geometry helpers.
module geo;

import std.core.*;

/// A 2D point.
pub struct Point {
    /// Horizontal.
    pub f32 x;
    f32 hidden;
}

/// Squared length of `p`; see [Point].
pub f32 len2(Point* self) { return self.x * self.x; }

@if(target.os == "windows") pub string SEP = "\\";
@if(target.os != "windows") pub string SEP = "/";

void internal() {}

/// Returns `Option.None` for zero.
///
/// ```vex
/// Point p = Point { x: 2 };
/// assert_eq(p.len2(), 4.0);
/// ```
pub Option<int> nonzero(int v) { if (v == 0) return none(); return some(v); }
"#;

fn doc_set(private: bool) -> crate::doc::DocSet {
    let path = PathBuf::from("src/geo.vx");
    let read = |_: &Path| Some(DOC_SRC.to_string());
    crate::doc::DocSet::load(&[(path, "src/geo.vx".into())], &read, crate::doc::DocOptions { title: "geo".into(), version: Some("1.0".into()), private, links: Vec::new() })
}

/// The doc model: pub items only, methods attached to their type, `@if` variants grouped with their
/// conditions, and names resolved to anchors.
#[test]
fn doc_set_groups_items_methods_and_if_variants() {
    use crate::doc::ItemKind;
    let set = doc_set(false);
    assert!(set.diags.list.is_empty(), "{}", set.diags.render(&set.sources, false));
    let m = &set.modules[0];
    assert_eq!(m.name, "geo");
    let names: Vec<(&str, ItemKind)> = m.items.iter().map(|i| (i.name.as_str(), i.kind)).collect();
    assert_eq!(names, [("Point", ItemKind::Struct), ("SEP", ItemKind::Constant), ("nonzero", ItemKind::Function)]);
    let point = &m.items[0];
    assert_eq!(point.methods.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["len2"]);
    let sep = &m.items[1];
    assert_eq!(sep.decls.len(), 2);
    assert_eq!(set.guard_text(sep.decls[1]).as_deref(), Some("target.os != \"windows\""));
    assert_eq!(set.resolve(0, &["Point"]).as_deref(), Some("i:geo.Point"));
    assert_eq!(set.resolve(0, &["Point", "len2"]).as_deref(), Some("i:geo.Point.len2"));
    assert_eq!(set.resolve(0, &["Point", "x"]).as_deref(), Some("i:geo.Point.x"));
    assert_eq!(set.resolve(0, &["Point", "hidden"]), None, "private fields are not documented");
    assert_eq!(set.resolve(0, &["internal"]), None);
    assert!(doc_set(true).modules[0].items.iter().any(|i| i.name == "internal"), "--private documents private items");
}

/// The page is self-contained and carries items, links, sources, the spec and the search index.
#[test]
fn doc_html_page_has_items_links_spec_and_search() {
    let html = crate::doc::html::render(&doc_set(false));
    for needle in [
        "id=\"m:geo\"",
        "id=\"i:geo.Point\"",
        "id=\"i:geo.Point.len2\"",
        "href=\"#i:geo.Point\"",          // `[Point]` in a doc comment and `Point*` in a signature
        "id=\"i:geo.SEP\"",
        "<template data-file=\"src/geo.vx\">",
        "id=\"tutorial:getting-started\"",
        "class=\"lesson-nav\"",
        "id=\"spec:generics\"",
        "id=\"search-data\"",
        "font/woff2;base64,",
    ] {
        assert!(html.contains(needle), "page lacks {needle}");
    }
    assert!(!html.contains("<script src") && !html.contains("<link rel=\"stylesheet\""), "the page must not load external files");
    assert!(!html.contains("id=\"i:geo.Point.hidden\""), "private fields must not be documented");
    // Exhaustive `@if` variants for `SEP` collapse to a single entry without redundant `@if` badges.
    let sep_start = html.find("id=\"i:geo.SEP\"").unwrap();
    let sep_end = html[sep_start..].find("</article>").unwrap() + sep_start;
    let sep_html = &html[sep_start..sep_end];
    assert_eq!(sep_html.matches("<div class=\"item-head\">").count(), 1, "expected one deduplicated head for SEP:\n{sep_html}");
    assert!(!sep_html.contains("class=\"cfg\""), "exhaustive @if variants should not emit a cfg badge:\n{sep_html}");
    assert!(!html.contains("<span class=\"tree-label\">packages</span>"), "standalone package should not wrap in packages");
}

/// Sidebar groups non-`std` roots under a collapsible `packages` entry, and `@if` deduplication
/// collapses identical multi-platform implementations while keeping genuinely platform-specific badges.
#[test]
fn doc_html_sidebar_packages_and_if_dedup() {
    let std_src = r#"module std.os;
@if(target.os == "linux") {
    /// OS name.
    pub string OS = "linux";
} @else @if(target.os == "windows") {
    /// OS name.
    pub string OS = "windows";
} @else {
    /// OS name.
    pub string OS = "other";
}
@if(target.os == "linux") {
    /// Linux-only helper.
    pub void epoll_wait() {}
}
@if(target.os == "linux") {
    pub void unix_only() {}
}
@if(target.os == "macos") {
    pub void unix_only() {}
}
"#;
    let pkg_src = r#"module gpu.device;
@if(target.arch != "wasm32") {
    /// Native backend.
    pub void submit() {}
}
@if(target.arch == "wasm32") {
    /// Web backend.
    pub void submit() {}
}
"#;
    let files = vec![(PathBuf::from("src/os.vx"), "src/os.vx".into()), (PathBuf::from("pkgs/gpu/src/device.vx"), "pkgs/gpu/src/device.vx".into())];
    let read = |p: &Path| {
        if p.ends_with("os.vx") { Some(std_src.to_string()) } else { Some(pkg_src.to_string()) }
    };
    let set = crate::doc::DocSet::load(&files, &read, crate::doc::DocOptions { title: "std".into(), version: None, private: false, links: Vec::new() });
    let html = crate::doc::html::render(&set);

    // Sidebar has `std` and collapsible `packages` containing `gpu`.
    assert!(html.contains("<span class=\"tree-label\">packages</span>"), "sidebar should group packages");
    assert!(html.contains("<span class=\"tree-label\">gpu</span>"), "packages group should contain gpu");

    let section = |id: &str| {
        let s = html.find(&format!("id=\"{id}\"")).unwrap();
        let e = html[s..].find("</article>").unwrap() + s;
        &html[s..e]
    };

    // Exhaustive `@if/@else` global collapses to 1 head without `@if` badge.
    let os = section("i:std.os.OS");
    assert_eq!(os.matches("<div class=\"item-head\">").count(), 1, "{os}");
    assert!(!os.contains("class=\"cfg\""), "{os}");

    // Single-platform item keeps its `@if` badge.
    let epoll = section("i:std.os.epoll_wait");
    assert_eq!(epoll.matches("<div class=\"item-head\">").count(), 1, "{epoll}");
    assert!(epoll.contains("@if(target.os == &quot;linux&quot;)"), "{epoll}");

    // Non-exhaustive multi-platform item collapses to 1 head with combined `@if(a || b)`.
    let unix = section("i:std.os.unix_only");
    assert_eq!(unix.matches("<div class=\"item-head\">").count(), 1, "{unix}");
    assert!(unix.contains("@if(target.os == &quot;linux&quot; || target.os == &quot;macos&quot;)"), "{unix}");

    // Complementary `@if` branches with different doc comments collapse to 1 head + labeled variant docs.
    let submit = section("i:gpu.device.submit");
    assert_eq!(submit.matches("<div class=\"item-head\">").count(), 1, "{submit}");
    assert!(submit.contains("class=\"doc variant-doc\""), "{submit}");
    assert!(submit.contains("Native backend.") && submit.contains("Web backend."), "{submit}");
}

/// Snippets split into imports, declarations and test statements.
#[test]
fn doctest_split_snippet_separates_declarations() {
    let parts = crate::doctest::split_snippet(
        "import std.io;\nstruct P { int x; }\nint twice(int v) {\n    return v * 2;\n}\nT id<T>(T v) { return v; }\nP p = P { x: 1 };\nif (p.x > 0) {\n    _ = twice(p.x);\n} else {\n    _ = 0;\n}\nfor (i in 0..3) { _ = i; }\n",
    );
    assert_eq!(parts.imports, ["import std.io;"]);
    assert!(parts.items.contains("struct P") && parts.items.contains("int twice") && parts.items.contains("T id<T>"), "{}", parts.items);
    assert!(parts.body.contains("P p = P { x: 1 };") && parts.body.contains("} else {") && parts.body.contains("for (i in 0..3)"), "{}", parts.body);
    assert!(!parts.body.contains("struct") && !parts.items.contains("P p ="));
}

/// `vmm test --doc` builds every ```vex block of a package into a test and fails on a wrong example.
#[test]
fn doc_tests_run_and_report_failures() {
    let root = scratch("doctest_pkg");
    let _ = std::fs::remove_dir_all(root.join("target"));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("vmm.toml"), "[package]\nname = \"geo\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::write(root.join("src/lib.vx"), DOC_SRC).unwrap();
    let proj = crate::vmm::resolve_project_with_cache(&root, false, &root.join("cache")).unwrap();
    let (_, n) = crate::vmm::build_doc_tests(&proj, false, None, None).unwrap().expect("one snippet");
    assert_eq!(n, 1);
    assert_eq!(crate::vmm::run_doc_tests(&proj, false, None, None).unwrap(), 0);
    std::fs::write(root.join("src/lib.vx"), DOC_SRC.replace("assert_eq(p.len2(), 4.0);", "assert_eq(p.len2(), 5.0);")).unwrap();
    assert_ne!(crate::vmm::run_doc_tests(&proj, false, None, None).unwrap(), 0, "a failing example fails the run");
    assert!(crate::vmm::build_doc_tests(&proj, false, Some("nothing-matches"), None).unwrap().is_none());
}

/// A literal range bound takes the other bound's type: `0..xs.len` iterates `usize`.
#[test]
fn range_literal_bound_takes_other_bound_type() {
    let src = "module m;\nint total(int[] xs) {\n    mut int t = 0;\n    for (i in 0..xs.len) { t += xs[i]; }\n    for (j in -3..t) { _ = j; }\n    return t;\n}\n";
    assert!(codes(src).is_empty(), "{:?}", codes(src));
    assert!(c_of(src).contains("size_t i"), "the index is a usize:\n{}", c_of(src));
    assert!(codes("module m;\nvoid f(usize n, i64 m) { for (i in n..m) {} }\n").contains(&"E0308"), "two non-literal bounds of different types still mismatch");
}

/// A `T*` method may be called on a temporary unless its result could point into it.
#[test]
fn method_on_temporary_receiver() {
    let ok = "module m;\nstruct P { int x; }\nint get(P* self) { return self.x; }\nP make() { return P { x: 4 }; }\nint main() { assert_eq(make().get(), 4); return 0; }\n";
    let c = c_of(ok);
    assert!(c.contains("m_get((m_P[1]){ m_make() })"), "temporary gets compound-literal storage:\n{c}");
    let (ok_c, err) = clang_strict(&c, "temp_receiver");
    assert!(ok_c, "{err}");
    let escaping = "module m;\nstruct P { int x; }\nint* field(P* self) { return &self.x; }\nP make() { return P { x: 4 }; }\nvoid f() { int* p = make().field(); _ = p; }\n";
    assert!(codes(escaping).contains(&"E0745"));
    let mutating = "module m;\nstruct P { int x; }\nvoid bump(mut P* self) { self.x += 1; }\nP make() { return P { x: 4 }; }\nvoid f() { make().bump(); }\n";
    assert!(!codes(mutating).is_empty(), "a `mut self` receiver still needs a mutable place");
}

/// Built-in lookup and ordinary method lookup share a single visit to each receiver in a chain.
#[test]
fn chained_method_receiver_is_checked_once() {
    let src = r#"
module m;
struct Builder {}
Builder make(int n) { _ = n; return Builder {}; }
Builder step(Builder self) { return self; }
int main() { _ = make(missing).step().step().step(); return 0; }
"#;
    assert_eq!(codes(src), ["E0425"]);
}

/// Empty structs may end with `;` instead of `{}` (including with interface lists and generics).
#[test]
fn empty_struct_semicolon() {
    let src = r#"
module m;

interface Counter {
    int value(self);
}

struct Plain;
pub struct Zero : Counter;
struct Tag<T>;
struct Braced : Counter {}

int value(Zero* self) { return 0; }
int value(Braced* self) { return 1; }

int main() {
    Plain p = Plain {};
    Zero z = Zero {};
    Braced b = Braced {};
    Tag<int> t = Tag<int> {};
    Counter c0 = &z;
    Counter c1 = &b;
    _ = p;
    _ = t;
    assert_eq(c0.value() + c1.value(), 1);
    return 0;
}
"#;
    let out = compile_str("empty_semi.vx", src);
    let c = out.c_code.as_ref().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    let (ok, err) = clang_strict(c, "empty_struct_semicolon");
    assert!(ok, "clang rejected C:\n{err}\n{c}");
    assert_eq!(build_and_run(&out, "empty_struct_semicolon_run"), "");

    assert!(codes("module m;\nstruct Bad\nint main() { return 0; }\n").contains(&"E0201"));

    let formatted = crate::fmt::format_source("struct Zero:Counter;\n", crate::fmt::FormatOptions::default());
    assert_eq!(formatted, "struct Zero : Counter;\n");

    let parts = crate::doctest::split_snippet("struct Zero : Counter;\nZero z = Zero {};\n");
    assert!(parts.items.contains("struct Zero : Counter;"), "{}", parts.items);
    assert!(parts.body.contains("Zero z = Zero {};"), "{}", parts.body);
}

#[test]
fn cpp_import_full_game_engine_features() {
    let Some(tc) = crate::toolchain::Toolchain::detect_default() else { return };
    if tc.kind == crate::toolchain::CcKind::Gcc {
        return;
    }
    let dir = scratch("cpp_import_full");
    let hdr = r#"
#pragma once
#include <cstdint>
#include <string>
#include <string_view>

namespace engine {
    enum class Target : uint32_t { Spirv = 1, Wgsl = 2 };
    enum Flag { FlagNone = 0, FlagDebug = 7 };
    inline constexpr int ENGINE_VER = 42;

    namespace math {
        struct Vec2 { float x; float y; };
        inline Vec2 add_vec(const Vec2& a, Vec2 b) { return Vec2{ a.x + b.x, a.y + b.y }; }
        inline void bump(int& v, int by = 3) { v += by; }
    }

    // COM / Slang-style virtual interface hierarchy
    struct IUnknown {
        virtual ~IUnknown() = default;
        virtual int ref_count() const { return 1; }
    };

    struct ISession : public IUnknown {
        virtual int compile(std::string_view src, Target t) const = 0;
        virtual void release() = 0;
    };

    class SessionImpl : public ISession {
        int bias_;
    public:
        explicit SessionImpl(int bias) : bias_(bias) {}
        int compile(std::string_view src, Target t) const override {
            return bias_ + static_cast<int>(src.size()) + static_cast<int>(t);
        }
        void release() override { delete this; }
    };

    inline ISession* create_session(int bias = 10) { return new SessionImpl(bias); }

    class Counter {
        int val_;
        std::string tag_;
    public:
        Counter(int start, int step = 1) : val_(start + step), tag_("cnt") {}
        ~Counter() = default;
        int add(int a, int b = 2) { val_ += a + b; return val_; }
        double add(double a, double b) const { return static_cast<double>(val_) + a + b; }
        std::string format_tag(const std::string& prefix) const { return prefix + ":" + tag_; }
        std::string_view raw_tag() const { return tag_; }
        static int magic() { return 99; }
    };

    template<typename T>
    struct Box {
        T item;
        T get() const { return item; }
    };
    using IntBox = Box<int>;
    inline IntBox make_box(int v) { return IntBox{ v }; }
}
"#;
    std::fs::write(dir.join("engine.hpp"), hdr).unwrap();
    let vx = r#"
module main;
@cpp_import("engine.hpp") as cpp;
@c_import("stdio.h") as c;

int main() {
    cpp.engine.math.Vec2 a = cpp.engine.math.Vec2 { x: 1.5, y: 2.5 };
    cpp.engine.math.Vec2 b = cpp.engine.math.Vec2 { x: 2.5, y: 3.5 };
    cpp.engine.math.Vec2 s = cpp.engine.math.add_vec(a, b);
    assert_eq(s.x, 4.0);
    assert_eq(s.y, 6.0);

    mut int n = 10;
    cpp.engine.math.bump(&mut n);
    assert_eq(n, 13);
    cpp.engine.math.bump(&mut n, 7);
    assert_eq(n, 20);

    cpp.engine.Target t = cpp.engine.Target.Wgsl;
    assert_eq(t == cpp.engine.Target.Wgsl, true);
    assert_eq(t as u32, 2);
    assert_eq(cpp.engine.FlagDebug as i32, 7);
    assert_eq(cpp.engine.ENGINE_VER, 42);

    mut cpp.engine.ISession? sess = cpp.engine.create_session();
    if (var s = sess) {
        assert_eq(s.ref_count(), 1);
        assert_eq(s.compile("shader", t), 18);
        s.release();
    }

    mut cpp.engine.Counter* cnt = cpp.engine.Counter.new(5);
    assert_eq(cpp.engine.Counter.magic(), 99);
    assert_eq(cnt.add(4), 12);
    assert_eq(cnt.add(1.5, 2.5), 16.0);
    string lbl = cnt.format_tag("ok");
    assert_eq(lbl == "ok:cnt", true);
    string raw = cnt.raw_tag();
    assert_eq(raw == "cnt", true);
    cnt.delete();

    cpp.engine.IntBox bx = cpp.engine.make_box(77);
    assert_eq(bx.item, 77);
    assert_eq(bx.get(), 77);

    c.printf("cpp_ok\n");
    return 0;
}
"#;
    let entry = dir.join("main.vx");
    std::fs::write(&entry, vx).unwrap();
    let cfg = crate::driver::CompileConfig {
        include_dirs: vec![dir.clone()],
        toolchain: Some(tc.clone()),
        ..Default::default()
    };
    let out = crate::driver::compile_project(&entry, &|p| std::fs::read_to_string(p).ok(), &cfg);
    let c_code = out.c_code.as_ref().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    let shim = out.cpp_shim.as_deref().expect("cpp_shim should be emitted");
    // Emitted C23 must still pass strict -std=c23 -Wall -Wextra -pedantic -Werror!
    let (ok_c, err_c) = clang_strict(c_code, "cpp_import_strict_c23");
    assert!(ok_c, "generated C23 failed strict check:\n{err_c}\n{c_code}");

    let c_file = dir.join("main.c");
    std::fs::write(&c_file, c_code).unwrap();
    let exe = tc.exe_name(&dir.join("app"));
    let job = crate::toolchain::CcJob {
        c_file: &c_file,
        exe: &exe,
        release: false,
        include_dirs: vec![dir.clone()],
        lib_dirs: vec![],
        libs: vec![],
        cflags: vec![],
        cpp_shim: Some(crate::toolchain::CppShimJob {
            code: shim,
            std: "c++20",
            include_dirs: std::slice::from_ref(&dir),
            cxxflags: &[],
        }),
        progress: crate::progress::Progress::silent(),
    };
    tc.compile(&job).unwrap();
    let run = Command::new(&exe).output().unwrap();
    assert!(run.status.success(), "stderr: {}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "cpp_ok\n");
}

#[test]
fn cpp_import_exception_caught_as_panic() {
    let Some(tc) = crate::toolchain::Toolchain::detect_default() else { return };
    if tc.kind == crate::toolchain::CcKind::Gcc {
        return;
    }
    let dir = scratch("cpp_import_exc");
    std::fs::write(
        dir.join("boom.hpp"),
        "#pragma once\n#include <stdexcept>\ninline int fail_now() { throw std::runtime_error(\"boom from cpp\"); }\n",
    )
    .unwrap();
    let entry = dir.join("main.vx");
    std::fs::write(&entry, "module main;\n@cpp_import(\"boom.hpp\") as b;\nint main() { return b.fail_now(); }\n").unwrap();
    let cfg = crate::driver::CompileConfig {
        include_dirs: vec![dir.clone()],
        toolchain: Some(tc.clone()),
        ..Default::default()
    };
    let out = crate::driver::compile_project(&entry, &|p| std::fs::read_to_string(p).ok(), &cfg);
    let c_code = out.c_code.as_ref().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    let shim = out.cpp_shim.as_deref().unwrap();
    let c_file = dir.join("main.c");
    std::fs::write(&c_file, c_code).unwrap();
    let exe = tc.exe_name(&dir.join("boom_app"));
    tc.compile(&crate::toolchain::CcJob {
        c_file: &c_file,
        exe: &exe,
        release: false,
        include_dirs: vec![dir.clone()],
        lib_dirs: vec![],
        libs: vec![],
        cflags: vec![],
        cpp_shim: Some(crate::toolchain::CppShimJob { code: shim, std: "c++20", include_dirs: std::slice::from_ref(&dir), cxxflags: &[] }),
        progress: crate::progress::Progress::silent(),
    })
    .unwrap();
    let run = Command::new(&exe).output().unwrap();
    assert!(!run.status.success());
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(stderr.contains("boom from cpp"), "expected caught C++ exception message, got: {stderr}");
}

#[test]
fn cpp_import_vmm_project_incremental() {
    let Some(tc) = crate::toolchain::Toolchain::detect_default() else { return };
    if tc.kind == crate::toolchain::CcKind::Gcc {
        return;
    }
    let root = scratch("cpp_vmm_pkg");
    let _ = std::fs::remove_dir_all(root.join("target"));
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join("cpp")).unwrap();
    std::fs::write(
        root.join("vmm.toml"),
        "[package]\nname = \"cppdemo\"\nversion = \"0.1.0\"\n\n[cpp]\nstd = \"c++20\"\ninclude_dirs = [\"cpp\"]\n",
    )
    .unwrap();
    std::fs::write(root.join("cpp/m.hpp"), "#pragma once\nnamespace m { inline int mul(int a, int b = 3) { return a * b; } }\n").unwrap();
    std::fs::write(
        root.join("src/main.vx"),
        "module cppdemo;\n@cpp_import(\"m.hpp\") as c;\n@c_import(\"stdio.h\") as stdio;\nint main() { stdio.printf(\"%d\\n\", c.m.mul(7)); return 0; }\n",
    )
    .unwrap();
    let proj = crate::vmm::resolve_project_with_cache(&root, false, &root.join("cache")).unwrap();
    let art = crate::vmm::build_project(&proj, false, false).unwrap();
    let run = Command::new(&art.exe_file).output().unwrap();
    assert!(run.status.success(), "stderr: {}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(String::from_utf8_lossy(&run.stdout), "21\n");
    let art2 = crate::vmm::build_project(&proj, false, false).unwrap();
    assert!(art2.cached, "second incremental build with C++ shim should be cached");
}

#[test]
fn cpp_import_diagnostics() {
    assert!(codes("module m;\n@cpp_import(\"foo.hpp\");\n").contains(&"E0204"));
    assert!(codes("module m;\n@cpp_import(\"definitely_nonexistent_vex_cpp_header.hpp\") as x;\n").contains(&"E0461"));

    let Some(tc) = crate::toolchain::Toolchain::detect_default() else { return };
    if tc.kind == crate::toolchain::CcKind::Gcc {
        return;
    }
    let dir = scratch("cpp_import_diags");
    std::fs::write(
        dir.join("d.hpp"),
        "#pragma once\nstruct Abs { virtual void f() = 0; };\nclass Opaque { int x; public: Opaque() : x(0) {} void mutate() { x++; } };\n",
    )
    .unwrap();
    let check = |src: &str| -> Vec<String> {
        let p = dir.join("t.vx");
        std::fs::write(&p, src).unwrap();
        let cfg = crate::driver::CompileConfig { include_dirs: vec![dir.clone()], toolchain: Some(tc.clone()), ..Default::default() };
        let out = crate::driver::compile_project(&p, &|x| std::fs::read_to_string(x).ok(), &cfg);
        out.diags.list.iter().map(|d| d.code.to_string()).collect()
    };
    assert!(check("gc module m;\n@cpp_import(\"d.hpp\") as d;\nvoid f() {}\n").contains(&"E0952".to_string()));
    assert!(check("module m;\n@cpp_import(\"d.hpp\") as d;\nvoid f() { _ = d.Abs.new(); }\n").contains(&"E0599".to_string()));
    assert!(check("module m;\n@cpp_import(\"d.hpp\") as d;\nvoid f() { _ = d.Opaque {}; }\n").contains(&"E0574".to_string()));
    assert!(check("module m;\n@cpp_import(\"d.hpp\") as d;\nvoid f(d.Opaque* p) { p.mutate(); }\n").contains(&"E0596".to_string()));
}

#[test]
fn simd_end_to_end() {
    let src = r#"
module simd_demo;
@c_import("stdio.h") as c;

struct Pair {
    f32x4 a;
    f32x4 b;
}

int main() {
    f32x4 a = f32x4(1.0, -2.0, 3.0, -4.0);
    f32x4 b = f32x4.splat(2.0);
    mut f32x4 s = a + b;
    s += f32x4.zero();
    s[0] = 10.0;
    f32x4 ab = a.abs();
    f32x4 sq = f32x4(4.0, 9.0, 16.0, 25.0).sqrt();
    f32x4 mn = a.min(b);
    f32x4 mx = a.max(b);
    i32x4 mask = a > f32x4.zero();
    f32x4 sel = mask.select(a, b);
    f32x4 sw = a.swizzle(3, 2, 1, 0);
    f32x4 sh = a.shuffle(b, 0, 1, 4, 5);

    mut f32[8] buf = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
    f32x4 lo = f32x4.load(&buf[0]);
    f32x4 hi = f32x4.load_slice(buf, 4);
    (lo + hi).store_slice(&mut buf, 0);
    (lo * hi).store(&mut buf[4]);

    i32x4 ia = i32x4(10, 20, 30, 40);
    i32x4 ib = i32x4(3, 6, 9, 12);
    i32x4 ic = (ia - ib) & i32x4.splat(0xFF);
    u8x16 ub = u8x16.splat(2);

    Pair p = Pair { a: a, b: b };
    usize sz = @sizeof(f32x4);
    usize ln = a.len;

    c.printf("%.0f %.0f %.0f %.0f %.0f %.0f %.0f %.0f %.0f %d %d %zu %zu\n",
        s.sum() as f64,
        ab.sum() as f64,
        sq.sum() as f64,
        mn.sum() as f64,
        mx.sum() as f64,
        sel.sum() as f64,
        sw[0] as f64,
        sh.sum() as f64,
        (buf[0] + buf[7]) as f64,
        ic.sum(),
        ub.sum() as int,
        sz,
        ln + p.a.len - 4);
    return 0;
}
"#;
    let out = compile_str("simd_demo.vx", src);
    assert!(!out.diags.has_errors(), "{}", out.render_diagnostics(false));
    let (ok, err) = clang_strict(out.c_code.as_ref().unwrap(), "simd_end_to_end");
    assert!(ok, "clang_strict failed:\n{err}");
    let stdout = build_and_run(&out, "simd_end_to_end");
    assert_eq!(stdout, "13 10 14 -3 9 8 -4 3 38 70 32 16 4\n");
}

#[test]
fn simd_diagnostics() {
    // Mismatched vector types
    assert!(codes("module m;\nvoid f() { _ = f32x4.zero() + i32x4.zero(); }\n").contains(&"E0369"));
    // Bitwise on float vector
    assert!(codes("module m;\nvoid f() { _ = f32x4.zero() & f32x4.zero(); }\n").contains(&"E0369"));
    // Wrong constructor arity
    assert!(codes("module m;\nvoid f() { _ = f32x4(1.0, 2.0); }\n").contains(&"E0061"));
    // Constant lane index out of bounds
    assert!(codes("module m;\nvoid f() { f32x4 v = f32x4.zero(); _ = v[4]; }\n").contains(&"E0820"));
    // Immutable lane mutation
    assert!(codes("module m;\nvoid f() { f32x4 v = f32x4.zero(); v[0] = 1.0; }\n").contains(&"E0384"));
    // Address of SIMD lane
    assert!(codes("module m;\nvoid f() { f32x4 v = f32x4.zero(); _ = &v[0]; }\n").contains(&"E0745"));
    // Swizzle out of bounds & non-constant index
    assert!(codes("module m;\nvoid f() { f32x4 v = f32x4.zero(); _ = v.swizzle(0, 1, 2, 4); }\n").contains(&"E0820"));
    assert!(codes("module m;\nvoid f(int i) { f32x4 v = f32x4.zero(); _ = v.swizzle(i, 1, 2, 3); }\n").contains(&"E0015"));
    // sqrt on integer vector
    assert!(codes("module m;\nvoid f() { i32x4 v = i32x4.zero(); _ = v.sqrt(); }\n").contains(&"E0599"));
    // select on non-mask vector
    assert!(codes("module m;\nvoid f() { f32x4 v = f32x4.zero(); _ = v.select(v, v); }\n").contains(&"E0599"));
}

#[test]
fn lsp_cpp_import_completion_and_signature_help() {
    use crate::lsp::WorkspaceState;

    let ws = scratch("lsp-cpp-import");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();
    let header = r#"
#pragma once
extern int global_count;
enum OldColor { RED = 1, GREEN = 2 };
typedef int MyInt;
int top_add(int a, int b);
int top_add(int a, int b, int c);

namespace engine {
    enum class Mode { Fast, Accurate };
    struct Vec2 {
        float x;
        float y;
        float len_sq() const;
    };
    class Counter {
        int val;
    public:
        Counter();
        Counter(int initial);
        ~Counter();
        void inc(int step = 1);
        int get() const;
        static Counter* from_zero();
    };
    class Abstract {
    public:
        virtual ~Abstract() = default;
        virtual int run() = 0;
    };
    int scale(int x, int factor = 2);
}
"#;
    std::fs::write(ws.join("demo.hpp"), header).unwrap();
    let main_file = ws.join("main.vx");
    let labels = |items: &[serde_json::Value]| {
        items
            .iter()
            .map(|i| i["label"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };

    let mut state = WorkspaceState::new();
    let mut check = |src: &str, line: u32, col: u32| {
        state.overlays.insert(main_file.clone(), src.to_string());
        state.analyze_workspace(Some(&main_file));
        state.completion(&main_file, line, col)
    };

    // 1. `@cpp_import` directive at top level, not in expressions.
    let items = check("module main;\n@cpp\nint main() { return 0; }\n", 1, 4);
    let cpp_dir = items.iter().find(|i| i["label"] == "@cpp_import").expect("@cpp_import offered");
    assert!(cpp_dir["textEdit"]["newText"].as_str().unwrap().starts_with("cpp_import(\""));
    let expr_items = check("module main;\nint main() {\n    int x = @cpp\n    return 0;\n}\n", 2, 16);
    assert!(!labels(&expr_items).contains(&"@cpp_import".to_string()));

    // 2. Top-level C++ namespace completion (`cpp.`).
    let l = labels(&check("module main;\n@cpp_import(\"demo.hpp\") as cpp;\nint main() {\n    cpp.\n    return 0;\n}\n", 3, 8));
    for expected in ["engine", "top_add", "OldColor", "RED", "GREEN", "global_count", "MyInt"] {
        assert!(l.contains(&expected.to_string()), "expected `{expected}` in `cpp.`, got {l:?}");
    }

    // 3. Nested C++ namespace completion (`cpp.engine.`).
    let l = labels(&check("module main;\n@cpp_import(\"demo.hpp\") as cpp;\nint main() {\n    cpp.engine.\n    return 0;\n}\n", 3, 15));
    for expected in ["Mode", "Vec2", "Counter", "Abstract", "scale"] {
        assert!(l.contains(&expected.to_string()), "expected `{expected}` in `cpp.engine.`, got {l:?}");
    }

    // 4. Class static / constructor completion (`cpp.engine.Counter.` and `cpp.engine.Abstract.`).
    let l = labels(&check("module main;\n@cpp_import(\"demo.hpp\") as cpp;\nint main() {\n    cpp.engine.Counter.\n    return 0;\n}\n", 3, 23));
    assert!(l.contains(&"new".to_string()), "expected `new`, got {l:?}");
    assert!(l.contains(&"from_zero".to_string()), "expected `from_zero`, got {l:?}");
    assert!(!l.contains(&"inc".to_string()), "instance method should not be on class namespace: {l:?}");

    let l = labels(&check("module main;\n@cpp_import(\"demo.hpp\") as cpp;\nint main() {\n    cpp.engine.Abstract.\n    return 0;\n}\n", 3, 24));
    assert!(!l.contains(&"new".to_string()), "abstract class should not offer `new`: {l:?}");

    // 5. Scoped enum completion (`cpp.engine.Mode.`).
    let l = labels(&check("module main;\n@cpp_import(\"demo.hpp\") as cpp;\nint main() {\n    cpp.engine.Mode.\n    return 0;\n}\n", 3, 20));
    assert_eq!(l, vec!["Fast".to_string(), "Accurate".to_string()]);

    // 6. Instance completion on `mut Counter*` (methods + delete) vs `Counter*` (const methods only).
    let src_mut = "module main;\n@cpp_import(\"demo.hpp\") as cpp;\nvoid f(mut cpp.engine.Counter* c) {\n    c.\n}\n";
    let l = labels(&check(src_mut, 3, 6));
    assert!(l.contains(&"inc".to_string()) && l.contains(&"get".to_string()) && l.contains(&"delete".to_string()), "got {l:?}");

    let src_const = "module main;\n@cpp_import(\"demo.hpp\") as cpp;\nvoid f(cpp.engine.Counter* c) {\n    c.\n}\n";
    let l = labels(&check(src_const, 3, 6));
    assert!(l.contains(&"get".to_string()), "expected const method `get`, got {l:?}");
    assert!(!l.contains(&"inc".to_string()), "non-const `inc` should not be offered on immutable ptr: {l:?}");
    assert!(!l.contains(&"delete".to_string()), "`delete` should not be offered on immutable ptr: {l:?}");

    // 7. POD struct instance completion (fields + methods) and struct literal field completion.
    let src_pod = "module main;\n@cpp_import(\"demo.hpp\") as cpp;\nvoid f(cpp.engine.Vec2 v) {\n    v.\n}\n";
    let l = labels(&check(src_pod, 3, 6));
    assert!(l.contains(&"x".to_string()) && l.contains(&"y".to_string()) && l.contains(&"len_sq".to_string()), "got {l:?}");

    let src_lit = "module main;\n@cpp_import(\"demo.hpp\") as cpp;\nvoid f() {\n    cpp.engine.Vec2 v = cpp.engine.Vec2 { x: 1.0,  };\n    _ = v;\n}\n";
    let l = labels(&check(src_lit, 3, 50));
    assert_eq!(l, vec!["y".to_string()]);

    // 8. Signature help for C++ free function overloads, constructor, static method, and instance method.
    let mut sig = |src: &str, line: u32, col: u32| {
        state.overlays.insert(main_file.clone(), src.to_string());
        state.analyze_workspace(Some(&main_file));
        state.signature_help(&main_file, line, col)
    };
    let h = sig("module main;\n@cpp_import(\"demo.hpp\") as cpp;\nvoid f() {\n    int x = cpp.top_add(1, 2, \n}\n", 3, 30)
        .expect("signature help for overloaded C++ free function");
    assert_eq!(h["signatures"].as_array().unwrap().len(), 2);
    assert_eq!(h["activeParameter"], 2);

    let h = sig("module main;\n@cpp_import(\"demo.hpp\") as cpp;\nvoid f() {\n    mut cpp.engine.Counter* c = cpp.engine.Counter.new(\n}\n", 3, 55)
        .expect("signature help for C++ ctor");
    assert_eq!(h["signatures"].as_array().unwrap().len(), 2);

    let h = sig("module main;\n@cpp_import(\"demo.hpp\") as cpp;\nvoid f(mut cpp.engine.Counter* c) {\n    c.inc(\n}\n", 3, 10)
        .expect("signature help for C++ instance method");
    assert!(h["signatures"][0]["label"].as_str().unwrap().contains("inc("));
}

#[test]
fn vex_packages_gpu_resolution_and_manifest() {
    let dir = crate::driver::bundled_package_dir("gpu").expect("pkgs/gpu should be discovered");
    assert!(dir.join("src/lib.vx").is_file());
    assert!(dir.join("vmm.toml").is_file());
    assert!(crate::driver::bundled_package_dir("nonexistent_pkg_xyz").is_none());

    let m = crate::vmm::Manifest::parse(
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\nvex_packages = [\"gpu\"]\n",
        Path::new("vmm.toml"),
    )
    .expect("manifest with vex_packages should parse");
    assert_eq!(m.package.vex_packages, vec!["gpu".to_string()]);
    assert!(m.to_toml_string().contains("vex_packages = [\"gpu\"]"));
}

#[test]
fn runtime_libs_are_bundled_next_to_executables() {
    use crate::vmm::{Manifest, build_project, new_project, resolve_project_with_cache};

    if crate::driver::std_package_dir().is_none() {
        return;
    }
    let ws = scratch("runtime-libs");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(ws.join("vendor")).unwrap();
    std::fs::write(ws.join("vendor/libfake.so"), b"fake shared library").unwrap();
    let app = ws.join("app");
    new_project(&app, false).unwrap();
    let os = std::env::consts::OS;
    let manifest_path = app.join("vmm.toml");
    let mut text = std::fs::read_to_string(&manifest_path).unwrap();
    text.push_str(&format!(
        "\n[[runtime_libs]]\nname = \"libfake.so\"\nos = \"{os}\"\nsearch = [\"$VEX_TEST_UNSET_DIR/x\", \"../vendor\"]\n\n\
         [[runtime_libs]]\nname = \"libother.so\"\nos = \"not-this-os\"\nsearch = [\"../vendor\"]\nrequired = true\n"
    ));
    std::fs::write(&manifest_path, &text).unwrap();

    // The manifest round-trips the entries.
    let m = Manifest::load(&manifest_path).unwrap();
    assert_eq!(m.runtime_libs.len(), 2);
    assert!(m.runtime_libs[1].required && !m.runtime_libs[0].required);
    let again = Manifest::parse(&m.to_toml_string(), &manifest_path).unwrap();
    assert_eq!(again.runtime_libs, m.runtime_libs);

    // Matching OS: copied next to the executable (unset `$VAR` entries are skipped);
    // the other OS's entry is ignored even though it is `required`.
    let cache_dir = ws.join("cache");
    let proj = resolve_project_with_cache(&app, false, &cache_dir).unwrap();
    let art = build_project(&proj, false, false).unwrap();
    let dir = art.exe_file.parent().unwrap();
    assert_eq!(std::fs::read(dir.join("libfake.so")).unwrap(), b"fake shared library");
    assert!(!dir.join("libother.so").exists());

    // A missing optional library is skipped; a missing required one fails the build.
    std::fs::remove_file(ws.join("vendor/libfake.so")).unwrap();
    std::fs::remove_file(dir.join("libfake.so")).unwrap();
    assert!(build_project(&proj, false, false).is_ok());
    let text = text.replace(&format!("os = \"{os}\"\n"), &format!("os = \"{os}\"\nrequired = true\n"));
    std::fs::write(&manifest_path, &text).unwrap();
    let proj = resolve_project_with_cache(&app, false, &cache_dir).unwrap();
    let e = build_project(&proj, false, false).unwrap_err();
    assert!(e.contains("libfake.so"), "{e}");
}

#[test]
fn pre_build_hooks_run_per_os_and_skip_when_outputs_exist() {
    use crate::vmm::{Manifest, build_project, new_project, resolve_project_with_cache};

    if crate::driver::std_package_dir().is_none() {
        return;
    }
    let ws = scratch("pre-build-hooks");
    let _ = std::fs::remove_dir_all(&ws);
    let app = ws.join("app");
    new_project(&app, false).unwrap();

    let os = std::env::consts::OS;
    let script_rel = if cfg!(windows) { "scripts/gen.bat" } else { "scripts/gen.sh" };
    std::fs::create_dir_all(app.join("scripts")).unwrap();
    if cfg!(windows) {
        std::fs::write(app.join(script_rel), "@echo off\r\necho ran> generated.txt\r\n").unwrap();
    } else {
        std::fs::write(app.join(script_rel), "#!/usr/bin/env bash\necho ran > generated.txt\n").unwrap();
    }

    let manifest_path = app.join("vmm.toml");
    let mut text = std::fs::read_to_string(&manifest_path).unwrap();
    text.push_str(&format!(
        "\n[[pre_build]]\nname = \"gen\"\nos = [\"{os}\"]\nscript = \"{script_rel}\"\noutputs = [\"generated.txt\"]\n\n\
         [[pre_build]]\nname = \"other-os\"\nos = \"not-this-os\"\nscript = \"scripts/missing.sh\"\n"
    ));
    std::fs::write(&manifest_path, &text).unwrap();

    let m = Manifest::load(&manifest_path).unwrap();
    assert_eq!(m.pre_build.len(), 2);

    let cache_dir = ws.join("cache");
    let proj = resolve_project_with_cache(&app, false, &cache_dir).unwrap();
    build_project(&proj, false, false).unwrap();
    assert!(app.join("generated.txt").exists());

    // Subsequent build skips hook because `outputs` already exist.
    std::fs::write(app.join("generated.txt"), b"cached").unwrap();
    build_project(&proj, false, false).unwrap();
    assert_eq!(std::fs::read(app.join("generated.txt")).unwrap(), b"cached");
}

#[test]
fn ecs_package_tests_pass() {
    use crate::vmm::{build_project, resolve_project_with_cache};
    let dir = crate::driver::bundled_package_dir("ecs").expect("pkgs/ecs should be discovered");
    let proj = resolve_project_with_cache(&dir, false, &scratch("ecs-pkg-cache")).unwrap();
    let art = build_project(&proj, false, true).unwrap_or_else(|e| panic!("ecs tests: {e}"));
    let run = Command::new(&art.exe_file).output().unwrap();
    assert!(run.status.success(), "ecs tests: {}", String::from_utf8_lossy(&run.stdout));
}

#[test]
fn mail_package_tests_pass() {
    use crate::vmm::{build_project, resolve_project_with_cache};
    let dir = crate::driver::bundled_package_dir("mail").expect("pkgs/mail should be discovered");
    let proj = resolve_project_with_cache(&dir, false, &scratch("mail-pkg-cache")).unwrap();
    let art = build_project(&proj, false, true).unwrap_or_else(|e| panic!("mail tests: {e}"));
    let run = Command::new(&art.exe_file).output().unwrap();
    assert!(run.status.success(), "mail tests: {}", String::from_utf8_lossy(&run.stdout));
}

#[test]
fn signed_package_tests_pass() {
    use crate::vmm::{build_project, resolve_project_with_cache};
    let dir = crate::driver::bundled_package_dir("signed").expect("pkgs/signed should be discovered");
    let proj = resolve_project_with_cache(&dir, false, &scratch("signed-pkg-cache")).unwrap();
    let art = build_project(&proj, false, true).unwrap_or_else(|e| panic!("signed tests: {e}"));
    let run = Command::new(&art.exe_file).output().unwrap();
    assert!(run.status.success(), "signed tests: {}", String::from_utf8_lossy(&run.stdout));
}

#[test]
fn py_package_tests_pass() {
    use crate::vmm::{build_project, resolve_project_with_cache};
    let dir = crate::driver::bundled_package_dir("py").expect("pkgs/py should be discovered");
    let proj = resolve_project_with_cache(&dir, false, &scratch("py-pkg-cache")).unwrap();
    let art = build_project(&proj, false, true).unwrap_or_else(|e| panic!("py tests: {e}"));
    let run = Command::new(&art.exe_file).output().unwrap();
    assert!(run.status.success(), "py tests: {}", String::from_utf8_lossy(&run.stdout));
}

#[test]
fn llm_package_tests_pass() {
    use crate::vmm::{build_project, resolve_project_with_cache};
    let dir = crate::driver::bundled_package_dir("llm").expect("pkgs/llm should be discovered");
    let proj = resolve_project_with_cache(&dir, false, &scratch("llm-pkg-cache")).unwrap();
    let art = build_project(&proj, false, true).unwrap_or_else(|e| panic!("llm tests: {e}"));
    let run = Command::new(&art.exe_file).output().unwrap();
    assert!(run.status.success(), "llm tests: {}", String::from_utf8_lossy(&run.stdout));
}

#[test]
fn update_package_tests_pass() {
    use crate::vmm::{build_project, resolve_project_with_cache};
    let dir = crate::driver::bundled_package_dir("update").expect("pkgs/update should be discovered");
    let proj = resolve_project_with_cache(&dir, false, &scratch("update-pkg-cache")).unwrap();
    let art = build_project(&proj, false, true).unwrap_or_else(|e| panic!("update tests: {e}"));
    let run = Command::new(&art.exe_file).output().unwrap();
    assert!(run.status.success(), "update tests: {}", String::from_utf8_lossy(&run.stdout));
}

#[test]
fn license_package_tests_pass() {
    use crate::vmm::{build_project, resolve_project_with_cache};
    let dir = crate::driver::bundled_package_dir("license").expect("pkgs/license should be discovered");
    let proj = resolve_project_with_cache(&dir, false, &scratch("license-pkg-cache")).unwrap();
    let art = build_project(&proj, false, true).unwrap_or_else(|e| panic!("license tests: {e}"));
    let run = Command::new(&art.exe_file).output().unwrap();
    assert!(run.status.success(), "license tests: {}", String::from_utf8_lossy(&run.stdout));
}

#[test]
fn app_package_tests_pass() {
    use crate::vmm::{build_project, resolve_project_with_cache};
    let dir = crate::driver::bundled_package_dir("app").expect("pkgs/app should be discovered");
    let proj = resolve_project_with_cache(&dir, false, &scratch("app-pkg-cache")).unwrap();
    let art = build_project(&proj, false, true).unwrap_or_else(|e| panic!("app tests: {e}"));
    let run = Command::new(&art.exe_file).output().unwrap();
    assert!(run.status.success(), "app tests: {}", String::from_utf8_lossy(&run.stdout));
}

/// Copies a vmm project (its manifest and `src/`) into `to`, so a test can edit and build it without
/// touching the repository.
#[cfg(unix)]
fn copy_project(from: &Path, to: &Path) {
    fn copy_dir(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap().map(|e| e.unwrap()) {
            let dest = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy_dir(&entry.path(), &dest);
            } else {
                std::fs::copy(entry.path(), dest).unwrap();
            }
        }
    }
    copy_dir(&from.join("src"), &to.join("src"));
    std::fs::copy(from.join("vmm.toml"), to.join("vmm.toml")).unwrap();
}

#[cfg(unix)]
fn build_vmm_exe(dir: &Path) -> PathBuf {
    use crate::vmm::{build_project, resolve_project_with_cache};
    let proj = resolve_project_with_cache(dir, false, &dir.join("cache")).unwrap();
    build_project(&proj, false, false).unwrap_or_else(|e| panic!("{}: {e}", dir.display())).exe_file
}

/// Serves the files of `dir` over HTTP on a loopback port for the rest of the test process.
#[cfg(unix)]
fn serve_static_files(dir: PathBuf) -> u16 {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut conn in listener.incoming().flatten() {
            let mut request = Vec::new();
            let mut buf = [0u8; 4096];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                match conn.read(&mut buf) {
                    Ok(n) if n > 0 => request.extend_from_slice(&buf[..n]),
                    _ => break,
                }
            }
            let text = String::from_utf8_lossy(&request);
            let name = text.split_whitespace().nth(1).unwrap_or("/").trim_start_matches('/');
            let (status, body) = match std::fs::read(dir.join(name)) {
                Ok(body) => ("200 OK", body),
                Err(_) => ("404 Not Found", Vec::new()),
            };
            let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = conn.write_all(head.as_bytes()).and_then(|()| conn.write_all(&body));
        }
    });
    port
}

/// Runs `cmd` and returns its stdout, failing the test if it does not succeed.
#[cfg(unix)]
fn run_ok(cmd: &mut Command) -> String {
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "{cmd:?}: {}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[cfg(unix)]
fn build_vxrelease(work: &Path) -> PathBuf {
    let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("pkgs/update/tools/vxrelease");
    copy_project(&tool, &work.join("vxrelease"));
    build_vmm_exe(&work.join("vxrelease"))
}

/// Packs `binary` as release 2.0.0 of `product` and signs a stable manifest for this machine into `feed`.
#[cfg(unix)]
fn publish_release(vxrelease: &Path, key: &Path, feed: &Path, product: &str, binary: &Path, port: u16) {
    std::fs::create_dir_all(feed.join("pack")).unwrap();
    let named = feed.join("pack").join(product);
    std::fs::copy(binary, &named).unwrap();
    let archive = format!("{product}-2.0.0.tar.gz");
    run_ok(Command::new(vxrelease).arg("pack").arg(&named).arg("--out").arg(feed.join(&archive)));
    let os = if cfg!(target_os = "macos") { "macos" } else { "linux" };
    let arch = std::env::consts::ARCH;
    let description = format!(
        "product = \"{product}\"\nversion = \"2.0.0\"\n[[asset]]\nos = \"{os}\"\narch = \"{arch}\"\nfile = \"{archive}\"\nurl = \"http://127.0.0.1:{port}/{archive}\"\n"
    );
    std::fs::write(feed.join("release.toml"), description).unwrap();
    run_ok(Command::new(vxrelease).arg("sign").arg(feed.join("release.toml")).arg("--key").arg(key).arg("--out").arg(feed.join("stable.json")));
}

/// The whole loop of `examples/self_updating_cli`: sign and serve 2.0.0, and let 1.0.0 replace itself.
#[cfg(unix)]
#[test]
fn self_updating_cli_replaces_itself_from_a_signed_feed() {
    let work = scratch("self-update-loop");
    let _ = std::fs::remove_dir_all(&work);
    let vxrelease = build_vxrelease(&work);
    let project = work.join("greet");
    copy_project(&Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/self_updating_cli"), &project);
    std::fs::remove_file(project.join("src/keys.json")).unwrap();
    let key = work.join("vendor.key");
    run_ok(Command::new(&vxrelease).args(["keygen", "--id", "test", "--key"]).arg(&key).arg("--keyring").arg(project.join("src/keys.json")));

    std::fs::create_dir_all(work.join("install")).unwrap();
    let greet = work.join("install/greet");
    std::fs::copy(build_vmm_exe(&project), &greet).unwrap();
    std::fs::write(project.join("src/version.txt"), "2.0.0\n").unwrap();
    let v2 = build_vmm_exe(&project);
    let feed = work.join("feed");
    std::fs::create_dir_all(&feed).unwrap();
    let port = serve_static_files(feed.clone());
    publish_release(&vxrelease, &key, &feed, "greet", &v2, port);

    let tool = |args: &[&str]| {
        let mut cmd = Command::new(&greet);
        cmd.args(args)
            .env("GREET_FEED", format!("http://127.0.0.1:{port}/{{channel}}.json"))
            .env("GREET_DATA", work.join("data"))
            .env("GREET_UPDATE", "manual");
        cmd
    };
    assert_eq!(run_ok(&mut tool(&["--version"])), "1.0.0\n");

    // A tampered download is refused and the program stays as it was.
    let archive = feed.join("greet-2.0.0.tar.gz");
    let good = std::fs::read(&archive).unwrap();
    let mut bad = good.clone();
    let middle = bad.len() / 2;
    bad[middle] ^= 1;
    std::fs::write(&archive, bad).unwrap();
    let refused = tool(&["self-update"]).output().unwrap();
    assert!(!refused.status.success());
    assert_eq!(run_ok(&mut tool(&["--version"])), "1.0.0\n");

    std::fs::write(&archive, good).unwrap();
    let checked = run_ok(&mut tool(&["self-update", "--check"]));
    assert!(checked.contains("2.0.0 is available"), "{checked}");
    assert_eq!(run_ok(&mut tool(&["--version"])), "1.0.0\n");
    let updated = run_ok(&mut tool(&["self-update"]));
    assert!(updated.contains("Updated to 2.0.0"), "{updated}");
    assert_eq!(run_ok(&mut tool(&["--version"])), "2.0.0\n");
    let again = run_ok(&mut tool(&["self-update"]));
    assert!(again.contains("up to date"), "{again}");
}

/// `update.apply.handoff` over loopback: a broken release leaves the old server serving; a good one
/// takes over the same port and the old process exits.
#[cfg(target_os = "linux")]
#[test]
fn handoff_replaces_a_running_server() {
    use std::io::{BufRead, Read, Write};
    let work = scratch("handoff");
    let _ = std::fs::remove_dir_all(&work);
    let project = work.join("server-src");
    copy_project(&Path::new(env!("CARGO_MANIFEST_DIR")).join("pkgs/update/fixtures/handoff_server"), &project);
    let build_into = |version: &str, dir: PathBuf| {
        std::fs::write(project.join("src/version.txt"), version).unwrap();
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(build_vmm_exe(&project), dir.join("server")).unwrap();
    };
    build_into("1", work.join("run"));
    build_into("2", work.join("good/staged"));
    build_into("broken", work.join("bad/staged"));
    let v2 = std::fs::read(work.join("good/staged/server")).unwrap();

    let mut server = Command::new(work.join("run/server")).stdout(std::process::Stdio::piped()).spawn().unwrap();
    let mut line = String::new();
    std::io::BufReader::new(server.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let port: u16 = line.trim().parse().unwrap();
    // Reads to the end of the connection: the new process must not keep the old one's connections open.
    let ask = |request: String| {
        let mut conn = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        conn.set_read_timeout(Some(std::time::Duration::from_secs(60))).unwrap();
        conn.write_all(request.as_bytes()).unwrap();
        let mut reply = String::new();
        conn.read_to_string(&mut reply).unwrap();
        reply
    };

    assert_eq!(ask("version".into()), "1");
    assert_eq!(ask(format!("upgrade {}", work.join("bad").display())), "Unhealthy");
    assert_eq!(ask("version".into()), "1");
    let state = std::fs::read_to_string(work.join("bad/data/update-state.json")).unwrap();
    assert!(state.contains("\"2.0.0\""), "the failed version is recorded: {state}");

    assert_eq!(ask(format!("upgrade {}", work.join("good").display())), "ok");
    assert!(server.wait().unwrap().success(), "the old server exits");
    assert_eq!(ask("version".into()), "2");
    assert_eq!(std::fs::read(work.join("run/server")).unwrap(), v2, "the installed program was replaced");
    let mut conn = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    conn.write_all(b"quit").unwrap();
}

/// `vexd --update-feed`: the supervisor pulls a signed release and rolls it out behind its proxy.
#[cfg(target_os = "linux")]
#[test]
fn vexd_deploys_from_an_update_feed() {
    use std::io::{Read, Write};
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"));
    let work = scratch("vexd-feed");
    let _ = std::fs::remove_dir_all(&work);
    let vxrelease = build_vxrelease(&work);
    copy_project(&repo.join("pkgs/web/vexd"), &work.join("vexd-src"));
    let vexd = build_vmm_exe(&work.join("vexd-src"));
    copy_project(&repo.join("pkgs/update/fixtures/vexd_release"), &work.join("release-src"));
    let release = build_vmm_exe(&work.join("release-src"));

    let key = work.join("vendor.key");
    let ring = work.join("keys.json");
    run_ok(Command::new(&vxrelease).args(["keygen", "--id", "test", "--key"]).arg(&key).arg("--keyring").arg(&ring));
    let feed = work.join("feed");
    std::fs::create_dir_all(&feed).unwrap();
    let port = serve_static_files(feed.clone());
    publish_release(&vxrelease, &key, &feed, "svc", &release, port);

    let free_port = || std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let public = free_port();
    let log = std::fs::File::create(work.join("vexd.log")).unwrap();
    let mut daemon = Command::new(&vexd)
        .args(["--workers", "1", "--no-admin", "--no-sandbox", "--update-product", "svc", "--update-interval", "1"])
        .args(["--listen", &format!("127.0.0.1:{public}")])
        .args(["--worker-base-port", &free_port().clamp(1024, 64000).to_string()])
        .arg("--data-dir")
        .arg(work.join("data"))
        .arg("--update-keys")
        .arg(&ring)
        .args(["--update-feed", &format!("http://127.0.0.1:{port}/{{channel}}.json")])
        .env_remove("CI")
        .stdout(log.try_clone().unwrap())
        .stderr(log)
        .spawn()
        .unwrap();

    let request = || -> Option<String> {
        let mut conn = std::net::TcpStream::connect(("127.0.0.1", public)).ok()?;
        conn.set_read_timeout(Some(std::time::Duration::from_secs(2))).ok()?;
        conn.write_all(b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").ok()?;
        let mut reply = Vec::new();
        let _ = conn.read_to_end(&mut reply);
        Some(String::from_utf8_lossy(&reply).into_owned())
    };
    let began = std::time::Instant::now();
    let mut served = false;
    while !served && began.elapsed().as_secs() < 60 {
        served = request().is_some_and(|r| r.contains("from the feed 2.0"));
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    // SIGTERM, so the supervisor stops its workers.
    let _ = Command::new("kill").arg(daemon.id().to_string()).status();
    let exit = daemon.wait().unwrap();
    let output = std::fs::read_to_string(work.join("vexd.log")).unwrap();
    assert!(served, "the release from the feed never served:\n{output}");
    assert!(exit.success(), "vexd did not shut down cleanly:\n{output}");
}

#[test]
fn ecs_conflicting_systems_in_a_phase_are_rejected() {
    let src = r#"
module app;
import ecs;
import ecs.Table;

struct A { f32 x; }
struct World { ecs.Entities entities; Table<A> a; Table<A> b; }

void write(mut Table<A>* t) { _ = t.len(); }
void read(Table<A>* t, mut Table<A>* out) { _ = t.len() + out.len(); }

int main() {
    mut World w = ecs.create_world<World>(ctx.allocator);
    scope {
        spawn write(&mut w.a);
        spawn read(&w.a, &mut w.b);
    }
    return 0;
}
"#;
    let entry = PathBuf::from("ecs_conflict_test.vx");
    let cfg = crate::driver::CompileConfig { vex_packages: vec!["ecs".to_string()], ..Default::default() };
    let out = crate::driver::compile_project(
        &entry,
        &|p| if p == entry.as_path() { Some(src.to_string()) } else { std::fs::read_to_string(p).ok() },
        &cfg,
    );
    assert!(out.diags.list.iter().any(|d| d.code == "E0903"), "{}", out.render_diagnostics(false));
}

#[test]
fn vex_pkg_gpu_single_file_compile() {
    let src = r#"
module app;
import std.core.*;
import gpu;
import gpu.backend.*;

int main() {
    mut gpu.Device dev = gpu.open_with(BackendKind.Null).unwrap();
    defer dev.destroy();
    Capabilities caps = dev.capabilities();
    if (caps.compute) return 0;
    return 1;
}
"#;
    let entry = PathBuf::from("gpu_single_file_test.vx");
    let cfg = crate::driver::CompileConfig {
        vex_packages: vec!["gpu".to_string()],
        ..Default::default()
    };
    let out = crate::driver::compile_project(
        &entry,
        &|p| if p == entry.as_path() { Some(src.to_string()) } else { std::fs::read_to_string(p).ok() },
        &cfg,
    );
    assert!(out.c_code.is_some(), "single-file --pkg gpu compile failed:\n{}", out.render_diagnostics(false));
}

#[test]
fn gpu_module_writes_shader_bundle() {
    // Every `gpu module` also yields `<prefix>.vxshaders` (loaded by `gpu.bundle` for hot reload,
    // regenerated without a build by `vex artifacts`).
    let src = r#"
gpu module tint;

import std.math.vec.*;

@gpu.push
pub struct Params {
    pub gpu.BufferHandle out_buf;
    pub u32 count;
}

@gpu.compute(local_x: 8, local_y: 1, local_z: 1)
pub void cs_fill(Params* p) {
    u32 i = gpu.global_id(0);
    if (i < p.count) gpu.buffer_store<f32>(p.out_buf, i as usize, 1.0);
}
"#;
    let entry = PathBuf::from("tint.vx");
    let cfg = crate::driver::CompileConfig { vex_packages: vec!["gpu".to_string()], ..Default::default() };
    let out = crate::driver::compile_project(
        &entry,
        &|p| if p == entry.as_path() { Some(src.to_string()) } else { std::fs::read_to_string(p).ok() },
        &cfg,
    );
    assert!(out.c_code.is_some(), "gpu module compile failed:\n{}", out.render_diagnostics(false));
    let (_, bundle) = out
        .kind_files
        .iter()
        .find(|(n, _)| n.ends_with(".vxshaders"))
        .unwrap_or_else(|| panic!("no .vxshaders in {:?}", out.kind_files.iter().map(|f| &f.0).collect::<Vec<_>>()));
    assert!(bundle.starts_with("vxshaders 1\n"), "{bundle}");
    assert!(bundle.contains(" 7:cs_fill 2 8 1 1 "), "entry header:\n{bundle}");
    assert!(bundle.contains("\nspirv ") && bundle.contains("\nglsl ") && bundle.contains("\nmsl "), "{bundle}");
    assert!(bundle.contains("\nbindings 1 0 0 "), "buffer handle binding at offset 0:\n{bundle}");
    assert!(bundle.trim_end().ends_with("end"), "{bundle}");
}

#[test]
fn guide_lessons_are_listed() {
    for guide in crate::doc::guides::GUIDES {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("guides").join(guide.slug);
        let mut files: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|f| f.ends_with(".md"))
            .collect();
        files.sort();
        let listed: Vec<String> = guide.lessons.iter().map(|l| l.file.to_string()).collect();
        assert_eq!(listed, files, "guides::GUIDES for `{}` does not match guides/{}/", guide.slug, guide.slug);
        for l in guide.lessons {
            assert!(l.markdown.starts_with("# "), "{}/{}: must start with `# Title`", guide.slug, l.file);
        }
    }
}

#[test]
fn guide_links_resolve() {
    use crate::doc::guides::{GUIDES, guide_anchor};
    let mut anchors = std::collections::HashSet::new();
    for guide in GUIDES {
        for l in guide.lessons {
            let a = guide_anchor(guide.slug, l.slug);
            anchors.insert(a.clone());
            let (_, headings) = crate::doc::markdown::render_page(l.markdown, &|_| None, &a);
            anchors.extend(headings.into_iter().map(|(_, h, _)| h));
        }
    }
    let mut broken = Vec::new();
    for guide in GUIDES {
        for l in guide.lessons {
            for (i, _) in l.markdown.match_indices("](guide:") {
                let rest = &l.markdown[i + 8..];
                let target = &rest[..rest.find(')').unwrap_or(rest.len())];
                if !target.contains('<') && !anchors.contains(&format!("guide:{target}")) {
                    broken.push(format!("{}/{}: guide:{target}", guide.slug, l.file));
                }
            }
        }
    }
    assert!(broken.is_empty(), "broken guide links:\n{}", broken.join("\n"));
}

#[test]
fn guide_examples_compile_and_run() {
    use crate::doc::markdown::{code_blocks, unhide};
    let mut failures = Vec::new();
    let mut checked = 0;
    let mut ran = 0;
    for guide in crate::doc::guides::GUIDES {
        for lesson in guide.lessons {
            for (i, b) in code_blocks(lesson.markdown).iter().enumerate() {
                let flags = b.flags();
                if b.lang() != "vex" || flags.contains(&"ignore") {
                    continue;
                }
                let code: String = b.code.lines().map(|l| format!("{}\n", unhide(l))).collect();
                let first = code.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("//"));
                let has_module = first.is_some_and(|l| l.starts_with("module ") || l.split_whitespace().nth(1) == Some("module"));
                let src = if has_module { code } else { format!("module example;\n{code}") };
                let entry = PathBuf::from("guide_example.vx");
                let cfg = crate::driver::CompileConfig {
                    vex_packages: guide.packages.iter().map(|s| s.to_string()).collect(),
                    ..Default::default()
                };
                let read = |p: &Path| if p == entry.as_path() { Some(src.clone()) } else { std::fs::read_to_string(p).ok() };
                let out = crate::driver::compile_project(&entry, &read, &cfg);
                let errs: Vec<&str> = out.diags.list.iter().filter(|d| d.severity == crate::diagnostics::Severity::Error).map(|d| d.code).collect();
                if !errs.is_empty() {
                    failures.push(format!("--- {}/{} block {}:\n{src}\n{}", guide.slug, lesson.file, i + 1, out.render_diagnostics(false)));
                } else if !flags.contains(&"no_run") && src.contains("int main(") {
                    let dir = scratch(&format!("guide_{}_{}_{}", guide.slug, lesson.slug, i + 1));
                    let c_file = dir.join("prog.c");
                    let exe = dir.join("prog");
                    std::fs::write(&c_file, out.c_code.as_ref().unwrap()).unwrap();
                    let mut cmd = Command::new("clang");
                    cmd.args(["-std=c23", "-o"]).arg(&exe);
                    for inc in &out.package_roots {
                        cmd.arg("-I").arg(inc);
                    }
                    if cfg!(target_os = "linux") {
                        cmd.args(["-lm", "-pthread", "-ldl"]);
                    }
                    let build = cmd.arg(&c_file).output().unwrap();
                    if !build.status.success() {
                        failures.push(format!("--- {}/{} block {} (C build failed):\n{}", guide.slug, lesson.file, i + 1, String::from_utf8_lossy(&build.stderr)));
                    } else {
                        let run = Command::new(&exe).output().unwrap();
                        if !run.status.success() {
                            failures.push(format!("--- {}/{} block {} (exit {:?}):\n{}", guide.slug, lesson.file, i + 1, run.status.code(), String::from_utf8_lossy(&run.stderr)));
                        }
                        ran += 1;
                    }
                }
                checked += 1;
            }
        }
    }
    assert!(checked >= 10, "only {checked} guide examples found");
    assert!(ran >= 10, "only {ran} guide examples ran");
    assert!(failures.is_empty(), "{} of {checked} guide examples failed:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn auto_pad_aligns_gpu_structs_and_rejects_non_structs() {
    let src = r#"
module test_auto_pad;
import std.math.vec.Vec3;
import std.math.vec.Vec4;

@auto_pad
struct Uniforms {
    Vec4 tint;
    f32 time;
}

@auto_pad
struct Lit {
    Vec3 light_dir;
    Vec4 color;
    f32 time;
}

int main() {
    assert_eq(@sizeof(Uniforms), 32 as usize);
    assert_eq(@alignof(Uniforms), 16 as usize);
    assert_eq(@sizeof(Lit), 48 as usize);
    Lit l = Lit {};
    usize base = (&l) as usize;
    usize col_off = (&l.color) as usize - base;
    usize time_off = (&l.time) as usize - base;
    assert_eq(col_off, 16 as usize);
    assert_eq(time_off, 32 as usize);
    return 0;
}
"#;
    let entry = PathBuf::from("auto_pad.vx");
    let out = crate::driver::compile_project(
        &entry,
        &|p| if p == entry.as_path() { Some(src.to_string()) } else { std::fs::read_to_string(p).ok() },
        &crate::driver::CompileConfig::default(),
    );
    assert!(out.c_code.is_some(), "auto_pad failed:\n{}", out.render_diagnostics(false));
    let c = out.c_code.unwrap();
    clang_strict(&c, "auto_pad");
    let dir = scratch("auto_pad_run");
    let c_file = dir.join("prog.c");
    let exe = dir.join("prog");
    std::fs::write(&c_file, &c).unwrap();
    let mut cmd = Command::new("clang");
    cmd.args(["-std=c23", "-o"]).arg(&exe);
    for inc in &out.package_roots {
        cmd.arg("-I").arg(inc);
    }
    if cfg!(target_os = "linux") {
        cmd.arg("-lm");
    }
    let build = cmd.arg(&c_file).output().unwrap();
    assert!(build.status.success(), "C build failed: {}", String::from_utf8_lossy(&build.stderr));
    let run = Command::new(&exe).output().unwrap();
    assert!(run.status.success(), "runtime assert failed: {}", String::from_utf8_lossy(&run.stderr));

    // @auto_pad on a function must fail with E0840
    let bad = compile_str("bad_auto_pad.vx", "module m;\n@auto_pad\nvoid f() {}\n");
    assert!(bad.diags.list.iter().any(|d| d.code == "E0840"), "expected E0840, got:\n{}", bad.render_diagnostics(false));
}

const TRY_SRC: &str = r#"module m;

import std.core.*;
import std.fmt;
import std.string;

enum E { Bad, Worse }

Result<int, E> classify(int n) {
    if (n < 0) return err(E.Bad);
    if (n > 100) return err(E.Worse);
    return ok(n);
}

Result<int, E> doubled(int n) {
    int v = try classify(n);
    return ok(v * 2);
}

Status<E> check_all(int a, int b) {
    defer fmt.println("checked {} {}", [fmt.i(a as i64), fmt.i(b as i64)]);
    _ = try classify(a);
    _ = try classify(b);
    return Status.Ok;
}

Result<int, E> nested(int n) {
    return ok(try doubled(try classify(n)));
}

Result<int, E> chain(int n) {
    if (n == 0) {
        return ok(0);
    } else if ((try classify(n)) > 50) {
        return ok(2);
    }
    return ok(1);
}

Option<T> first<T>(T[] xs) {
    if (xs.len == 0) return none();
    return some(xs[0]);
}

Option<T> first_plus<T: num>(T[] xs) {
    T v = try first(xs);
    return some(v + 1);
}

int code(int n) {
    int v = classify(n) catch (e) {
        match (e) {
            E.Bad => return -1,
            E.Worse => return -2,
        }
    }
    return v;
}

int sum_valid(string[] xs) {
    mut int total = 0;
    for (x in xs) {
        u64 v = string.parse_u64(x, 10) catch continue;
        total += v as int;
    }
    return total;
}

int par_sum(int[] xs) {
    mut int total = 0;
    parallel for (x in xs) reduce(+: total) {
        int v = classify(x) catch continue;
        total += v;
    }
    return total;
}

Option<int> next(mut int* i) {
    *i += 1;
    if (*i > 3) return none();
    return some(*i);
}

int main() {
    fmt.println("{} {}", [fmt.i(doubled(4).unwrap() as i64), fmt.b(doubled(-4).is_err())]);
    fmt.println("{} {}", [fmt.b(check_all(1, 2).is_ok()), fmt.b(check_all(1, 200).is_err())]);
    fmt.println("{} {} {}", [fmt.i(nested(3).unwrap() as i64), fmt.i(chain(70).unwrap() as i64), fmt.b(chain(-1).is_err())]);
    int[3] a = [4, 5, 6];
    int[] none_left = a[0..0];
    fmt.println("{} {}", [fmt.i(first_plus(a[0..3]).unwrap() as i64), fmt.b(first_plus(none_left).is_none())]);
    fmt.println("{} {} {}", [fmt.i(code(5) as i64), fmt.i(code(-5) as i64), fmt.i(code(500) as i64)]);
    string[3] xs = ["1", "x", "5"];
    int[4] b = [1, 2, -3, 4];
    fmt.println("{} {}", [fmt.i(sum_valid(xs) as i64), fmt.i(par_sum(b) as i64)]);
    Option<string> missing = none();
    string home = missing ?? "/tmp";
    u64 port = string.parse_u64("x", 10) ?? 8080;
    Option<int> m = none<int>() ?? some(7);
    fmt.println("{} {} {}", [fmt.s(home), fmt.u(port), fmt.i(m.unwrap() as i64)]);
    mut int i = 0;
    mut int s = 0;
    while ((next(&mut i) ?? 0) != 0) { s += i; }
    fmt.println("{}", [fmt.i(s as i64)]);
    return 0;
}
"#;

/// `try` / `catch` / `??` on `Option` / `Result` / `Status` (spec/25-error-handling.md): behaviour, `defer`
/// on the failure path, generics, loops, `parallel for`, and clean C.
#[test]
fn try_catch_and_coalesce_on_results() {
    let out = compile_with_std("try.vx", TRY_SRC);
    let c = out.c_code.as_ref().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    assert!(out.diags.list.is_empty(), "{}", out.render_diagnostics(false));
    let (ok, err) = clang_strict_with_includes(c, "try-strict", &out.package_roots);
    assert!(ok, "{err}");
    assert_eq!(
        build_and_run(&out, "try-run"),
        "8 true\nchecked 1 2\nchecked 1 200\ntrue true\n6 2 true\n5 true\n5 -1 -2\n6 7\n/tmp 8080 7\n6\n"
    );
}

#[test]
fn try_catch_diagnostics() {
    let pre = "module m;\nimport std.core.*;\nenum A { X }\nenum B { Y }\nResult<int, A> fa() { return err(A.X); }\nOption<int> fo() { return none(); }\n";
    let cases: &[(&str, &str)] = &[
        ("Result<int, B> f() { int x = try fa(); return ok(x); }", "E0881"),
        ("void f() { _ = try fa(); }", "E0881"),
        ("Result<int, A> f() { int x = try fo(); return ok(x); }", "E0881"),
        ("test \"t\" { int x = try fa(); }", "E0881"),
        ("int f() { int y = 3; int x = try y; return x; }", "E0880"),
        ("Result<int, A> f() { int x = fo() catch (e) return err(A.X); return ok(x); }", "E0880"),
        ("int f() { Status<A> s = Status.Ok; int x = s ?? 1; return x; }", "E0880"),
        ("Result<int, A> f() { while ((try fa()) > 0) {} return ok(0); }", "E0882"),
        ("Result<int, A> f(bool b) { if (b && (try fa()) > 0) return ok(1); return ok(0); }", "E0882"),
        ("Result<int, A> f() { int x = fo() ?? try fa(); return ok(x); }", "E0882"),
        ("Result<int, A> f() { assert((try fa()) > 0); return ok(0); }", "E0882"),
        ("Result<int, A> f() { int x = fa() catch (e) { int z = 1; }; return ok(x); }", "E0883"),
        ("int f() { for (i in 0..3) { int x = fa() catch { match (i) { 0 => break, else => return 1, } }; } return 0; }", "E0883"),
        ("Result<int, A> f() { defer _ = try fa(); return ok(0); }", "E0805"),
        ("Result<int, A> f() { int x = fa() catch 5; return ok(x); }", "E0201"),
    ];
    for (body, code) in cases {
        let out = compile_with_std("try_err.vx", &format!("{pre}{body}\n"));
        let got: Vec<&str> = out.diags.list.iter().map(|d| d.code).collect();
        assert!(got.contains(code), "`{body}`: expected {code}, got {got:?}");
    }
}

/// Methods live in their type's module (E0593): a method added from another module would be callable
/// everywhere without an import and could clash with a same-named method elsewhere. Free functions in
/// another module are fine.
#[test]
fn methods_must_live_in_their_types_module() {
    let compile_two = |main: &str| {
        let shapes = "module shapes;\npub struct Circle { pub f32 r; }\npub f32 area(Circle* self) { return 3.0 * self.r * self.r; }\n".to_string();
        let main = main.to_string();
        let read = move |p: &Path| match p.to_str() {
            Some("main.vx") => Some(main.clone()),
            Some("shapes.vx") => Some(shapes.clone()),
            _ => std::fs::read_to_string(p).ok(),
        };
        compile(Path::new("main.vx"), &read, &[])
    };
    let bad = compile_two("module main;\nimport shapes;\nf32 diameter(shapes.Circle* self) { return 2.0 * self.r; }\nint main() { return 0; }\n");
    let codes: Vec<&str> = bad.diags.list.iter().map(|d| d.code).collect();
    assert_eq!(codes, vec!["E0593"], "{}", bad.render_diagnostics(false));
    let ok = compile_two("module main;\nimport shapes;\nf32 diameter(shapes.Circle* c) { return 2.0 * c.r; }\nint main() { shapes.Circle c = shapes.Circle { r: 1 }; return (diameter(&c) + c.area()) as int; }\n");
    assert!(ok.diags.list.is_empty(), "{}", ok.render_diagnostics(false));
}

#[test]
fn with_scoped_assignment() {
    let src = r#"module main;
import std.core.*;
import std.io;

context {
    int depth = 0;
    mut int*? sink = null;
}

enum E { Fail }

Result<int, E> fail_after_with() {
    with ctx.depth += 10;
    Result<int, E> r = err(E.Fail);
    int v = try r;
    return ok(v);
}

int early_return(mut int* p) {
    with *p = 99;
    return *p;
}

mut int g_calls = 0;
int next_idx() {
    g_calls += 1;
    return 1;
}

void main() {
    // 1. Normal block exit + nested with + compound op
    {
        with ctx.depth += 1;
        {
            with ctx.depth += 2;
            io.println(string.format(ctx.temp, "%d", ctx.depth));
        }
        io.println(string.format(ctx.temp, "%d", ctx.depth));
    }
    io.println(string.format(ctx.temp, "%d", ctx.depth));

    // 2. Early return
    mut int x = 5;
    int r = early_return(&mut x);
    io.println(string.format(ctx.temp, "%d %d", r, x));

    // 3. try failure
    _ = fail_after_with();
    io.println(string.format(ctx.temp, "%d", ctx.depth));

    // 4. Loop per-iteration, continue, break
    mut int sum = 0;
    for (i in 0..5) {
        with ctx.depth = i + 100;
        if (i == 1) continue;
        if (i == 3) break;
        sum += ctx.depth;
    }
    io.println(string.format(ctx.temp, "%d %d", sum, ctx.depth));

    // 5. Ordering with defer (reverse registration order)
    {
        mut int v = 1;
        defer io.println(string.format(ctx.temp, "d1=%d", v));
        with v = 2;
        defer io.println(string.format(ctx.temp, "d2=%d", v));
        io.println(string.format(ctx.temp, "in=%d", v));
    }

    // 6. Place evaluated once (sub-expression in index)
    mut int[3] arr = [10, 20, 30];
    {
        with arr[next_idx()] = 77;
        io.println(string.format(ctx.temp, "%d %d", arr[1], g_calls));
    }
    io.println(string.format(ctx.temp, "%d %d", arr[1], g_calls));

    // 7. &mut local into ctx accepted (no E0597)
    {
        mut int local_val = 42;
        with ctx.sink = &mut local_val;
        if (mut int* s = ctx.sink) {
            io.println(string.format(ctx.temp, "sink=%d", *s));
        }
    }
    io.println(string.format(ctx.temp, "sink_null=%d", ctx.sink == null));
}
"#;
    let out = compile_with_std("with.vx", src);
    let c = out.c_code.as_ref().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    assert!(out.diags.list.is_empty(), "{}", out.render_diagnostics(false));
    let (ok, err) = clang_strict_with_includes(c, "with-strict", &out.package_roots);
    assert!(ok, "{err}");
    assert_eq!(
        build_and_run(&out, "with-run"),
        "3\n1\n0\n99 5\n0\n202 0\nin=2\nd2=2\nd1=1\n77 1\n20 1\nsink=42\nsink_null=1\n"
    );
}

#[test]
fn with_diagnostics() {
    let cases: &[(&str, &str)] = &[
        ("void f() { with 1 + 2 = 3; }", "E0806"),
        ("int g() { return 1; } void f() { with g() = 2; }", "E0806"),
        ("void f() { mut atomic<int> a = 0; with a = 1; }", "E0806"),
        ("void f() { int x = 1; with x = 2; }", "E0384"),
        ("void f() { mut int x = 1; defer with x = 2; }", "E0805"),
        ("void f() { mut int x = 1; with x = true; }", "E0308"),
    ];
    for (body, code) in cases {
        let out = compile_str("with_err.vx", &format!("module m;\n{body}\n"));
        let got: Vec<&str> = out.diags.list.iter().map(|d| d.code).collect();
        assert!(got.contains(code), "`{body}`: expected {code}, got {got:?}");
    }
}

#[test]
fn errdefer_behavior() {
    let src = r#"module main;
import std.core.*;
import std.io;

enum E { Bad }

Result<int, E> maybe(bool fail) {
    if (fail) return err(E.Bad);
    return ok(42);
}

Result<int, E> via_try(bool fail) {
    defer io.println("d1");
    errdefer io.println("e1");
    defer io.println("d2");
    int x = try maybe(fail);
    return ok(x);
}

Result<int, E> via_return_err() {
    errdefer io.println("re1");
    return err(E.Bad);
}

Result<int, E> via_dynamic(bool fail) {
    defer io.println("dyn_d1");
    errdefer io.println("dyn_e1");
    defer io.println("dyn_d2");
    Result<int, E> r = maybe(fail);
    return r;
}

Option<int> via_option(bool fail) {
    errdefer io.println("opt_err");
    if (fail) return none();
    return some(7);
}

Status<E> via_status(bool fail) {
    errdefer io.println("st_err");
    if (fail) return Status.Err { error: E.Bad };
    return Status.Ok;
}

Result<int, E> block_and_loop() {
    {
        errdefer io.println("inner_block_should_not_run");
    }
    for (i in 0..4) {
        errdefer io.println("loop_should_not_run");
        if (i == 1) continue;
        if (i == 2) break;
    }
    return err(E.Bad);
}

void main() {
    io.println("--- try fail ---");
    _ = via_try(true);
    io.println("--- try ok ---");
    _ = via_try(false);
    io.println("--- return err ---");
    _ = via_return_err();
    io.println("--- dyn fail ---");
    _ = via_dynamic(true);
    io.println("--- dyn ok ---");
    _ = via_dynamic(false);
    io.println("--- opt ---");
    _ = via_option(true);
    _ = via_option(false);
    io.println("--- status ---");
    _ = via_status(true);
    _ = via_status(false);
    io.println("--- block/loop ---");
    _ = block_and_loop();
}
"#;
    let out = compile_with_std("errdefer.vx", src);
    let c = out.c_code.as_ref().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    assert!(out.diags.list.is_empty(), "{}", out.render_diagnostics(false));
    let (ok, err) = clang_strict_with_includes(c, "errdefer-strict", &out.package_roots);
    assert!(ok, "{err}");
    assert_eq!(
        build_and_run(&out, "errdefer-run"),
        "--- try fail ---\nd2\ne1\nd1\n--- try ok ---\nd2\nd1\n--- return err ---\nre1\n--- dyn fail ---\ndyn_d2\ndyn_e1\ndyn_d1\n--- dyn ok ---\ndyn_d2\ndyn_d1\n--- opt ---\nopt_err\n--- status ---\nst_err\n--- block/loop ---\n"
    );
}

#[test]
fn errdefer_diagnostics() {
    let pre = "module m;\nimport std.core.*;\nenum E { X }\n";
    let cases: &[(&str, &str)] = &[
        ("void f() { errdefer _ = 1; }", "E0884"),
        ("int f() { errdefer _ = 1; return 0; }", "E0884"),
        ("test \"t\" { errdefer _ = 1; }", "E0884"),
        ("Result<int, E> f() { defer errdefer _ = 1; return ok(0); }", "E0805"),
        ("Result<int, E> f() { errdefer errdefer _ = 1; return ok(0); }", "E0805"),
        ("Result<int, E> f() { parallel for (i in 0..4) { errdefer _ = i; } return ok(0); }", "E0906"),
    ];
    for (body, code) in cases {
        let out = compile_with_std("errdefer_err.vx", &format!("{pre}{body}\n"));
        let got: Vec<&str> = out.diags.list.iter().map(|d| d.code).collect();
        assert!(got.contains(code), "`{body}`: expected {code}, got {got:?}");
    }
}

#[test]
fn distinct_types_end_to_end() {
    let src = r#"module main;
import std.io;
import std.collections.map as hmap;
import std.collections.map.Map;
import std.sort;

pub distinct EntityId u32;
distinct Meters f32;
distinct Flag bool;

bool is_valid(EntityId self) {
    return self != 0;
}

void bump(mut EntityId* self) {
    *self += 1;
}

struct Entity {
    EntityId id;
    Meters height;
}

void main() {
    // Literals, arithmetic, comparisons, compound assignment
    mut EntityId a = 10;
    EntityId b = 20;
    EntityId c = a + b;
    assert_eq(c, 30);
    assert(a < b);
    a.bump();
    assert_eq(a, 11);
    assert(a.is_valid());

    // Float & bool distinct types
    Meters m1 = 1.5;
    Meters m2 = 2.5;
    Meters m3 = m1 + m2;
    assert(m3 == 4.0);
    Flag f = true;
    assert((!f) == false);

    // Explicit `as` casts both ways
    u32 raw = c as u32;
    EntityId back = raw as EntityId;
    assert_eq(back, c);

    // Indexing requires `as`
    int[3] xs = [100, 200, 300];
    EntityId idx = 1;
    assert_eq(xs[idx as usize], 200);

    // Generic bounds: sort (`ord`) and Map key (`eq` + hash)
    mut EntityId[3] ids = [30, 10, 20];
    sort.sort<EntityId>(&mut ids);
    assert_eq(ids[0], 10);
    assert_eq(ids[1], 20);
    assert_eq(ids[2], 30);

    mut Map<EntityId, int> table = hmap.create<EntityId, int>(ctx.allocator);
    defer table.destroy();
    _ = table.put(ids[1], 999);
    mut int found = 0;
    if (int* p = table.get(20)) {
        found = *p;
    }
    assert_eq(found, 999);

    // @fields reports the distinct name as type_name
    var fs = @fields(Entity);
    io.println(string.format(ctx.temp, "%.*s %.*s %d %d", fs[0].type_name.len as int, fs[0].type_name.ptr, fs[1].type_name.len as int, fs[1].type_name.ptr, c as u32, found));
}
"#;
    let out = compile_with_std("distinct.vx", src);
    let c = out.c_code.as_ref().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    assert!(out.diags.list.is_empty(), "{}", out.render_diagnostics(false));
    assert!(c.contains("typedef uint32_t main_EntityId;"), "expected typedef in generated C:\n{c}");
    assert!(c.contains("typedef float main_Meters;"), "expected float typedef in generated C");
    let (ok, err) = clang_strict_with_includes(c, "distinct-strict", &out.package_roots);
    assert!(ok, "{err}");
    assert_eq!(build_and_run(&out, "distinct-run"), "EntityId Meters 30 999\n");
}

#[test]
fn distinct_diagnostics() {
    let pre = "module m;\ndistinct EntityId u32;\ndistinct MeshId u32;\ndistinct Flag bool;\n";
    let cases: &[(&str, &str)] = &[
        ("void f() { EntityId e = 1; u32 u = e; }", "E0308"),
        ("void f() { u32 u = 1; EntityId e = u; }", "E0308"),
        ("void f() { EntityId e = 1; MeshId m = e; }", "E0308"),
        ("void f() { EntityId e = 1; u32 u = 2; _ = e + u; }", "E0369"),
        ("void f() { EntityId e = 1; MeshId m = 2; _ = e + m; }", "E0369"),
        ("void f() { EntityId e = 1; u32 u = 2; _ = e == u; }", "E0369"),
        ("void f() { EntityId e = 1; int[4] xs = []; _ = xs[e]; }", "E0308"),
        ("distinct Bad string;", "E0416"),
        ("struct S { int x; } distinct Bad S;", "E0416"),
        ("distinct A B; distinct B A;", "E0416"),
    ];
    for (body, code) in cases {
        let out = compile_str("distinct_err.vx", &format!("{pre}{body}\n"));
        let got: Vec<&str> = out.diags.list.iter().map(|d| d.code).collect();
        assert!(got.contains(code), "`{body}`: expected {code}, got {got:?}");
    }
}

#[test]
fn distinct_methods_locality() {
    let ids = "module ids;\npub distinct EntityId u32;\n".to_string();
    let main = "module main;\nimport ids;\nbool bad(ids.EntityId self) { return self != 0; }\nvoid main() {}\n".to_string();
    let read = move |p: &Path| match p.to_str() {
        Some("main.vx") => Some(main.clone()),
        Some("ids.vx") => Some(ids.clone()),
        _ => std::fs::read_to_string(p).ok(),
    };
    let out = compile(Path::new("main.vx"), &read, &[]);
    let codes: Vec<&str> = out.diags.list.iter().map(|d| d.code).collect();
    assert_eq!(codes, vec!["E0593"], "{}", out.render_diagnostics(false));
}

#[test]
fn distinct_clib_header() {
    let src = r#"clib module idlib;

pub distinct EntityId u32;

pub EntityId next_id(EntityId id) {
    return id + 1;
}
"#;
    let out = compile_with_std("idlib.vx", src);
    let c = out.c_code.clone().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    assert!(out.diags.list.is_empty(), "{}", out.render_diagnostics(false));
    let (ok, err) = clang_strict(&c, "distinct_clib_c");
    assert!(ok, "{err}");
    let header = out.kind_files.iter().find(|(p, _)| p == "idlib.h").map(|(_, h)| h.clone()).expect("idlib.h");
    assert!(header.contains("typedef uint32_t idlib_EntityId;"), "missing typedef in header:\n{header}");
    assert!(header.contains("idlib_EntityId idlib_next_id(idlib_EntityId id);"), "missing fn in header:\n{header}");
}

#[test]
fn lsp_generic_methods_chained_dot_and_builtin_attrs() {
    use crate::lsp::WorkspaceState;

    let ws = scratch("lsp-generic-dot-attrs");
    let _ = std::fs::remove_dir_all(&ws);
    std::fs::create_dir_all(&ws).unwrap();
    let main_file = ws.join("main.vx");

    let labels = |items: &[serde_json::Value]| {
        items
            .iter()
            .map(|i| i["label"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };

    let mut state = WorkspaceState::new();
    let mut check = |src: &str, line: u32, col: u32| {
        state.overlays.insert(main_file.clone(), src.to_string());
        state.analyze_workspace(Some(&main_file));
        state.completion(&main_file, line, col)
    };

    // 1. Generic struct methods on a chained field receiver (`self.stores.`) while incomplete.
    let src_generic = r#"module main;
import std.collections.list.List;
import std.core.Option;

struct Inner {
    List<int> stores;
    Option<int> opt;
}

struct World {
    List<int> stores;
    Inner inner;
}

void f(mut World* self) {
    self.stores.
}
"#;
    let l = labels(&check(src_generic, 15, 16));
    for expected in ["items_mut", "items", "push", "len", "destroy", "alloc", "buf"] {
        assert!(l.contains(&expected.to_string()), "expected `{expected}` on `self.stores.`, got {l:?}");
    }

    // 2. Deeper chained field access (`self.inner.stores.` and `self.inner.opt.`).
    let src_deep = src_generic.replace("    self.stores.", "    self.inner.stores.");
    let l = labels(&check(&src_deep, 15, 22));
    assert!(l.contains(&"items_mut".to_string()), "expected `items_mut` on `self.inner.stores.`, got {l:?}");

    let src_enum = src_generic.replace("    self.stores.", "    self.inner.opt.");
    let l = labels(&check(&src_enum, 15, 19));
    assert!(l.contains(&"is_some".to_string()) && l.contains(&"unwrap".to_string()), "expected Option methods on `self.inner.opt.`, got {l:?}");

    // 3. Built-in attributes (`@borrow`, `@view`, `@auto_pad`) in item position, not in expressions.
    let src_attr = "module main;\n@\nvoid f() {}\n";
    let l = labels(&check(src_attr, 1, 1));
    for expected in ["@borrow", "@view", "@auto_pad"] {
        assert!(l.contains(&expected.to_string()), "expected `{expected}` at item position, got {l:?}");
    }
    let src_attr_after_if = "module main;\n@if(target.os == \"linux\") @\nvoid f() {}\n";
    let l = labels(&check(src_attr_after_if, 1, 27));
    assert!(l.contains(&"@borrow".to_string()), "expected `@borrow` after `@if(...)`, got {l:?}");

    let src_expr = "module main;\nvoid f() {\n    usize x = @\n}\n";
    let l = labels(&check(src_expr, 2, 15));
    assert!(!l.contains(&"@borrow".to_string()) && !l.contains(&"@view".to_string()) && !l.contains(&"@auto_pad".to_string()), "built-in attrs should not appear in expressions: {l:?}");
    assert!(l.contains(&"@sizeof".to_string()), "expected `@sizeof` in expression: {l:?}");
}






#[test]
fn schema_reflection_describes_nested_types() {
    let src = r#"
module schema_demo;

enum Maybe { Some { u32 value }, None }
attribute Skip {}
attribute Tag for struct { string name; }

enum Color { Red, Green = 10 }
enum Shape { Circle { f32 r }, Rect { f32 w; f32 h }, Point }
struct V3 { f32 x; f32 y; f32 z; }
@Tag("ent") struct Ent {
    string name;
    V3 pos;
    u32[] kids;
    Maybe parent;
    @Skip int cache;
    Color c;
    Shape s;
    Ent[] children;
    f32[4] q;
}

usize count<T>() { Schema s = @schema(T); return s.types.len; }

int main() {
    Schema s = @schema(Ent, Tag, Skip);
    if (s.types[0].kind != 17 || s.types[0].pod || s.types[0].count != 9) return 1;
    SchemaType v3 = s.types[s.fields[1].type];
    if (v3.name != "V3" || !v3.pod || v3.size != 12 || v3.count != 3) return 2;
    if (s.fields[s.types[0].first + 4].attrs[1] == null) return 3;
    if (s.fields[0].attrs[1] != null) return 4;
    if (void* p = s.types[0].attrs[0]) {
        Tag* t = p as Tag*;
        if (t.name != "ent") return 5;
    } else {
        return 6;
    }
    SchemaType kids = s.types[s.fields[2].type];
    if (kids.kind != 16 || s.types[kids.elem].kind != 8) return 7;
    SchemaType children = s.types[s.fields[7].type];
    if (children.elem != 0) return 8;                       // recursive type: back to the root
    SchemaType shape = s.types[s.fields[6].type];
    if (shape.kind != 19 || shape.count != 3 || s.variants[shape.first + 1].name != "Rect") return 9;
    SchemaType color = s.types[s.fields[5].type];
    if (color.kind != 18 || s.variants[color.first + 1].discr != 10) return 10;
    SchemaType q = s.types[s.fields[8].type];
    if (q.kind != 15 || q.len != 4) return 11;
    if (s.fields[1].offset != 16) return 12;
    if (count<V3>() != 2) return 13;
    return 0;
}
"#;
    let out = compile_str("schema_demo.vx", src);
    assert!(out.c_code.is_some(), "{}", out.render_diagnostics(false));
    let c = out.c_code.clone().unwrap();
    let (ok, err) = clang_strict_with_includes(&c, "schema_demo", &out.package_roots);
    assert!(ok, "C failed:\n{err}");
    assert_eq!(build_and_run(&out, "schema_demo"), "");
}

#[test]
fn schema_reflection_errors() {
    let fn_attr = r#"
module m;
attribute Cmd for fn(int) -> int { string name; }
struct S { int a; }
void main() { Schema s = @schema(S, Cmd); _ = s; }
"#;
    assert!(codes(fn_attr).contains(&"E0842"), "{:?}", codes(fn_attr));
    let no_size = r#"
module m;
void main() { Schema s = @schema(void); _ = s; }
"#;
    assert!(codes(no_size).contains(&"E0844"), "{:?}", codes(no_size));
    let unknown = r#"
module m;
struct S { int a; }
void main() { Schema s = @schema(S, Missing); _ = s; }
"#;
    assert!(codes(unknown).contains(&"E0203"), "{:?}", codes(unknown));
}

#[test]
fn collect_slice_attr_c23_strict() {
    let src = r#"
module m;
attribute Route for fn() -> int { string path; string[] use; }

@Route(path: "/a", use: ["auth", "csrf"])
int a() { return 1; }

@Route("/b")
int b() { return 2; }

int main() {
    mut usize total = 0;
    for (r in @collect(Route)) {
        total += r.attr.use.len;
    }
    if (total != 2) return 1;
    return 0;
}
"#;
    let out = compile_str("collect_slice_attr.vx", src);
    assert!(out.c_code.is_some(), "{}", out.render_diagnostics(false));
    let c = out.c_code.clone().unwrap();
    let (ok, err) = clang_strict(&c, "collect_slice_attr");
    assert!(ok, "C failed:\n{err}");
    assert_eq!(build_and_run(&out, "collect_slice_attr"), "");
}

/// gcc builds: `@c_import` headers (std's included) are parsed by clang or zig (`Toolchain::header_parser`),
/// and the generated C is clean under `gcc -Wall -Werror` (an exhaustive `match` that returns from every arm
/// ends in `unreachable()`, else gcc reports -Wreturn-type).
#[test]
fn gcc_builds_std_programs_with_clean_c() {
    let Ok(tc) = crate::toolchain::Toolchain::select(Some("gcc"), None, false) else { return };
    if tc.header_parser().is_err() {
        return;
    }
    let dir = scratch("gcc-build");
    let src = dir.join("main.vx");
    std::fs::write(
        &src,
        "module main;\nimport std.fmt;\nenum Shape { Circle { f64 r }, Square { f64 side } }\nf64 area(Shape s) {\n    match (s) {\n        Shape.Circle { r } => return 3.0 * r * r,\n        Shape.Square { side } => return side * side,\n    }\n}\nint main() {\n    fmt.println(\"{}\", [fmt.f(area(Shape.Square { side: 4.0 }))]);\n    return 0;\n}\n",
    )
    .unwrap();
    let cfg = crate::driver::CompileConfig { toolchain: Some(tc.clone()), ..Default::default() };
    let out = crate::driver::compile_project(&src, &|p| std::fs::read_to_string(p).ok(), &cfg);
    let c = out.c_code.clone().unwrap_or_else(|| panic!("{}", out.render_diagnostics(false)));
    assert!(c.contains("unreachable();"), "{c}");
    let c_file = dir.join("prog.c");
    let exe = dir.join("prog");
    std::fs::write(&c_file, &c).unwrap();
    let mut cmd = Command::new(&tc.program);
    cmd.args(["-std=c23", "-Wall", "-Werror", "-Wno-unused-variable", "-Wno-unused-but-set-variable", "-o"]).arg(&exe);
    for inc in &out.package_roots {
        cmd.arg("-I").arg(inc);
    }
    let res = cmd.arg(&c_file).arg("-lm").output().unwrap();
    assert!(res.status.success(), "gcc:\n{}", String::from_utf8_lossy(&res.stderr));
    let run = Command::new(&exe).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&run.stdout).trim(), "16");
    let _ = std::fs::remove_dir_all(&dir);
}
