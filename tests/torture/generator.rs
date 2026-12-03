//! Seeded grammar-aware random typed Vex program generator.
//!
//! Generates self-contained, well-typed Vex programs exercising:
//! - Structs, methods, nested structs, value & pointer receivers
//! - Tagged enums and exhaustive `match`
//! - Generic functions (`T: ord`, `T: num`) and generic structs
//! - Fixed arrays, slices, `for (i in 0..n)`, `while`, `break`/`continue`
//! - Nullable pointers (`T?`, `if (T* p = ...)`, `??`)
//! - `defer` statements across nested blocks & loops
//! - `Arena` allocations + `defer a.destroy()`
//! - Safe bounded arithmetic (no signed overflow or div-by-zero) so emitted C can be verified
//!   with `clang -std=c23 -Wall -Wextra -pedantic -Werror`, `zig cc`, AND UBSan/ASan!

use crate::{Rng, base_seed, build_and_run_checked, check_c_strict, compile_str, torture_iters};
use std::fmt::Write as _;

struct ProgramGen {
    rng: Rng,
    out: String,
    local_id: usize,
}

impl ProgramGen {
    fn new(seed: u64) -> Self {
        Self {
            rng: Rng::new(seed),
            out: String::with_capacity(4096),
            local_id: 0,
        }
    }

    fn fresh(&mut self, prefix: &str) -> String {
        self.local_id += 1;
        format!("{prefix}_{}", self.local_id)
    }

    fn generate(mut self, seed: u64) -> String {
        writeln!(self.out, "// generated torture program (seed = {seed})").unwrap();
        writeln!(self.out, "module gen_{};", seed & 0xFFFF).unwrap();
        writeln!(self.out).unwrap();

        // Structs
        writeln!(self.out, "struct Vec2 {{ pub int x; pub int y; }}").unwrap();
        writeln!(self.out, "struct Box<T> {{ pub T val; pub int tag; }}").unwrap();
        writeln!(self.out, "enum Choice {{ Num {{ int n }}, Pair {{ int a, int b }}, Empty }}").unwrap();
        writeln!(self.out).unwrap();

        // Methods & generic helpers
        writeln!(self.out, "int dot(Vec2 self, Vec2 o) {{ return self.x * o.x + self.y * o.y; }}").unwrap();
        writeln!(self.out, "void shift(mut Vec2* self, int dx, int dy) {{ self.x += dx; self.y += dy; }}").unwrap();
        writeln!(self.out, "T pick_max<T: ord>(T a, T b) {{ if (a > b) {{ return a; }} return b; }}").unwrap();
        writeln!(self.out, "T add_num<T: num>(T a, T b) {{ return a + b; }}").unwrap();
        writeln!(self.out).unwrap();

        // Generate 2..=4 helper functions
        let num_fns = 2 + self.rng.usize_below(3);
        for f in 0..num_fns {
            self.gen_helper_fn(f);
        }

        // Generate main()
        writeln!(self.out, "int main() {{").unwrap();
        writeln!(self.out, "    mut int acc = 0;").unwrap();
        writeln!(self.out, "    mut Arena arena = Arena.create(4096);").unwrap();
        writeln!(self.out, "    defer arena.destroy();").unwrap();

        // Call each helper
        for f in 0..num_fns {
            let a = self.rng.range_i32(-20, 20);
            let b = self.rng.range_i32(-20, 20);
            writeln!(self.out, "    acc += helper_{f}({a}, {b});").unwrap();
        }

        // Random statements in main
        let stmts = 4 + self.rng.usize_below(6);
        for _ in 0..stmts {
            self.gen_stmt(1, true);
        }

        // Ensure acc is used
        writeln!(self.out, "    if (acc == 123456789) {{ return 1; }}").unwrap();
        writeln!(self.out, "    return 0;").unwrap();
        writeln!(self.out, "}}").unwrap();

        self.out
    }

    fn gen_helper_fn(&mut self, idx: usize) {
        writeln!(self.out, "int helper_{idx}(int a, int b) {{").unwrap();
        writeln!(self.out, "    mut int acc = a + b;").unwrap();
        let stmts = 3 + self.rng.usize_below(5);
        for _ in 0..stmts {
            self.gen_stmt(1, false);
        }
        // Clamp return value to keep downstream arithmetic overflow-free under UBSan
        writeln!(self.out, "    return acc % 1000;").unwrap();
        writeln!(self.out, "}}\n").unwrap();
    }

    fn gen_stmt(&mut self, indent: usize, has_arena: bool) {
        let pad = "    ".repeat(indent);
        let kind = self.rng.usize_below(if has_arena { 9 } else { 8 });
        match kind {
            // 0: Bounded arithmetic & generic call
            0 => {
                let v = self.fresh("v");
                let k1 = self.rng.range_i32(-50, 50);
                let k2 = self.rng.range_i32(1, 17);
                let expr = match self.rng.usize_below(4) {
                    0 => format!("pick_max({k1}, acc % 50)"),
                    1 => format!("add_num<int>({k1}, acc % 50)"),
                    2 => format!("(acc % 100) + {k1} - ({k2} * 2)"),
                    _ => format!("((acc % 64) ^ {k1}) + {k2}"),
                };
                writeln!(self.out, "{pad}int {v} = {expr};").unwrap();
                writeln!(self.out, "{pad}acc = (acc + {v}) % 10000;").unwrap();
            }
            // 1: Struct + method + Box<Vec2>
            1 => {
                let v = self.fresh("pt");
                let b = self.fresh("bx");
                let x = self.rng.range_i32(-10, 10);
                let y = self.rng.range_i32(-10, 10);
                let dx = self.rng.range_i32(-5, 5);
                let dy = self.rng.range_i32(-5, 5);
                writeln!(self.out, "{pad}mut Vec2 {v} = Vec2 {{ x: {x}, y: {y} }};").unwrap();
                writeln!(self.out, "{pad}{v}.shift({dx}, {dy});").unwrap();
                writeln!(self.out, "{pad}Box<Vec2> {b} = Box<Vec2> {{ val: {v}, tag: 1 }};").unwrap();
                writeln!(self.out, "{pad}acc = (acc + {b}.val.dot({v})) % 10000;").unwrap();
            }
            // 2: Tagged enum + exhaustive match
            2 => {
                let e = self.fresh("ch");
                let a = self.rng.range_i32(-30, 30);
                let b = self.rng.range_i32(-30, 30);
                let init = match self.rng.usize_below(3) {
                    0 => format!("Choice.Num {{ n: {a} }}"),
                    1 => format!("Choice.Pair {{ a: {a}, b: {b} }}"),
                    _ => "Choice.Empty".to_string(),
                };
                writeln!(self.out, "{pad}Choice {e} = {init};").unwrap();
                writeln!(self.out, "{pad}match (&{e}) {{").unwrap();
                writeln!(self.out, "{pad}    Choice.Num {{ n }} => {{ acc = (acc + *n) % 10000; }},").unwrap();
                writeln!(self.out, "{pad}    Choice.Pair {{ a, b }} => {{ acc = (acc + *a - *b) % 10000; }},").unwrap();
                writeln!(self.out, "{pad}    Choice.Empty => {{ acc = (acc + 1) % 10000; }},").unwrap();
                writeln!(self.out, "{pad}}}").unwrap();
            }
            // 3: Fixed array + slice + for loop
            3 => {
                let arr = self.fresh("arr");
                let sl = self.fresh("sl");
                let n = 3 + self.rng.usize_below(5);
                writeln!(self.out, "{pad}mut int[{n}] {arr};").unwrap();
                writeln!(self.out, "{pad}for (i in 0..{n}) {{ {arr}[i] = (i as int) + (acc % 7); }}").unwrap();
                writeln!(self.out, "{pad}int[] {sl} = {arr}[0..{n}];").unwrap();
                writeln!(self.out, "{pad}for (x in {sl}) {{ acc = (acc + x) % 10000; }}").unwrap();
            }
            // 4: Nullable pointer + unwrap + coalesce
            4 => {
                let val = self.fresh("nv");
                let fb = self.fresh("fb");
                let opt = self.fresh("opt");
                let p = self.fresh("p");
                let q = self.fresh("q");
                let k = self.rng.range_i32(-20, 20);
                let is_null = self.rng.chance(1, 2);
                writeln!(self.out, "{pad}int {val} = {k};").unwrap();
                writeln!(self.out, "{pad}int {fb} = 7;").unwrap();
                if is_null {
                    writeln!(self.out, "{pad}int? {opt} = null;").unwrap();
                } else {
                    writeln!(self.out, "{pad}int? {opt} = &{val};").unwrap();
                }
                writeln!(self.out, "{pad}if (int* {p} = {opt}) {{ acc = (acc + *{p}) % 10000; }}").unwrap();
                writeln!(self.out, "{pad}int* {q} = {opt} ?? &{fb};").unwrap();
                writeln!(self.out, "{pad}acc = (acc + *{q}) % 10000;").unwrap();
            }
            // 5: Nested block with defer + shadowing
            5 => {
                let k = self.rng.range_i32(1, 15);
                writeln!(self.out, "{pad}{{").unwrap();
                writeln!(self.out, "{pad}    defer acc = (acc + {k}) % 10000;").unwrap();
                if indent < 2 {
                    self.gen_stmt(indent + 1, has_arena);
                } else {
                    writeln!(self.out, "{pad}    int shadow = {k}; acc = (acc + shadow) % 10000;").unwrap();
                }
                writeln!(self.out, "{pad}}}").unwrap();
            }
            // 6: Bounded while loop with break/continue + defer
            6 => {
                let it = self.fresh("it");
                let limit = 2 + self.rng.usize_below(6);
                writeln!(self.out, "{pad}mut int {it} = 0;").unwrap();
                writeln!(self.out, "{pad}while ({it} < {limit}) {{").unwrap();
                writeln!(self.out, "{pad}    defer acc = (acc + 1) % 10000;").unwrap();
                writeln!(self.out, "{pad}    {it} += 1;").unwrap();
                writeln!(self.out, "{pad}    if ({it} == 2) {{ continue; }}").unwrap();
                writeln!(self.out, "{pad}    if ({it} == 5) {{ break; }}").unwrap();
                writeln!(self.out, "{pad}    acc = (acc + {it}) % 10000;").unwrap();
                writeln!(self.out, "{pad}}}").unwrap();
            }
            // 7: Conditional if / else if / else
            7 => {
                let c = self.rng.range_i32(-10, 10);
                writeln!(self.out, "{pad}if ((acc % 11) > {c}) {{").unwrap();
                writeln!(self.out, "{pad}    acc = (acc + 3) % 10000;").unwrap();
                writeln!(self.out, "{pad}}} else if (acc < 0) {{").unwrap();
                writeln!(self.out, "{pad}    acc = (acc + 5) % 10000;").unwrap();
                writeln!(self.out, "{pad}}} else {{").unwrap();
                writeln!(self.out, "{pad}    acc = (acc + 7) % 10000;").unwrap();
                writeln!(self.out, "{pad}}}").unwrap();
            }
            // 8: Arena allocation & slice
            _ => {
                let sl = self.fresh("asl");
                let p = self.fresh("ap");
                let len = 2 + self.rng.usize_below(8);
                writeln!(self.out, "{pad}mut int[] {sl} = arena.alloc_slice<int>({len});").unwrap();
                writeln!(self.out, "{pad}for (i in 0..{len}) {{ {sl}[i] = (i as int) * 2; }}").unwrap();
                writeln!(self.out, "{pad}mut Vec2* {p} = arena.alloc<Vec2>();").unwrap();
                writeln!(self.out, "{pad}{p}.x = {sl}[0]; {p}.y = {sl}[{len} - 1];").unwrap();
                writeln!(self.out, "{pad}acc = (acc + {p}.x + {p}.y) % 10000;").unwrap();
            }
        }
    }
}

fn run_generated_batch(seed_start: u64, count: usize, check_zig: bool) {
    for i in 0..count {
        let seed = seed_start.wrapping_add(i as u64);
        let src = ProgramGen::new(seed).generate(seed);

        let out = compile_str(&format!("gen_{seed}.vx"), &src);
        let c = out.c_code.as_deref().unwrap_or_else(|| {
            panic!(
                "GENERATED PROGRAM FAILED TO COMPILE (seed={seed}):\n{}\n--- source ---\n{src}",
                out.render_diagnostics(false)
            )
        });

        check_c_strict(c, &format!("gen-{seed}"), &out.package_roots, check_zig).unwrap_or_else(|e| {
            panic!("GENERATED PROGRAM EMITTED INVALID C23 (seed={seed}):\n{e}\n--- source ---\n{src}\n--- C ---\n{c}")
        });

        build_and_run_checked(&out, &format!("gen-run-{seed}")).unwrap_or_else(|e| {
            panic!("GENERATED PROGRAM FAILED AT RUNTIME/UBSAN (seed={seed}):\n{e}\n--- source ---\n{src}\n--- C ---\n{c}")
        });
    }
}

/// Fast deterministic batch of generated programs compiled, checked under strict C23 + zig cc,
/// and executed under UBSan/ASan.
#[test]
fn random_valid_programs_fast() {
    let seed = base_seed(0x1000_0000);
    run_generated_batch(seed, 8, true);
}

/// Heavy generated program soak test:
/// `cargo test --test torture random_valid_programs_soak -- --ignored`
#[test]
#[ignore]
fn random_valid_programs_soak() {
    let seed = base_seed(0x2000_0000);
    let count = torture_iters(100);
    run_generated_batch(seed, count, false);
}
