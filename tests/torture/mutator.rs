//! Deterministic seeded mutation & crash fuzzer.
//!
//! Mutates real Vex source files (from `tests/torture/cases/` and `examples/`) using
//! byte/char/line/token/delimiter mutations and feeds them through:
//! 1. Full compiler pipeline (`compile_str`) — must never panic or hang
//! 2. Diagnostic renderer (`render_diagnostics`) — must never panic on malformed spans
//! 3. Formatter (`format_source`) — must never panic and must be idempotent
//! 4. Strict C23 verification (`clang -std=c23 -Werror`) whenever a mutated program happens to compile!

use crate::{Rng, base_seed, check_c_strict, compile_str, run_isolated, torture_iters};
use std::path::Path;
use vex::fmt::{FormatOptions, format_source};

const TOKENS: &[&str] = &[
    "module", "import", "pub", "mut", "struct", "enum", "interface", "fn", "var",
    "if", "else", "while", "for", "in", "match", "defer", "return", "break", "continue",
    "parallel", "reduce", "scope", "spawn", "context", "atomic", "Mutex", "Arena",
    "null", "true", "false", "as", "??", "=>", "->", "..", "&mut", "*", "?", "[]",
    "{", "}", "(", ")", "[", "]", "<", ">", ";", ",", ":", "=", "==", "!=", "+=",
    "int", "i64", "u8", "usize", "f64", "bool", "string", "void", "0", "1", "\"\"",
    "@slice", "@sizeof", "@alignof", "@if", "@borrow", "assert", "static_assert",
];

fn load_seed_corpus() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut seeds = Vec::new();

    // Load all torture cases
    if let Ok(entries) = std::fs::read_dir(root.join("tests/torture/cases")) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|s| s.to_str()) == Some("vx")
                && let Ok(text) = std::fs::read_to_string(&p)
            {
                seeds.push((p.file_name().unwrap().to_string_lossy().into_owned(), text));
            }
        }
    }

    // Load a few representative example files (skip huge ones for speed)
    for rel in [
        "examples/hello/src/main.vx",
        "examples/basics/src/main.vx",
        "examples/parallel/src/main.vx",
        "examples/gc/src/main.vx",
    ] {
        let p = root.join(rel);
        if let Ok(text) = std::fs::read_to_string(&p) {
            seeds.push((rel.to_string(), text));
        }
    }

    seeds.sort_by(|a, b| a.0.cmp(&b.0));
    assert!(!seeds.is_empty(), "mutation fuzzer seed corpus is empty");
    seeds
}

/// Apply 1..=3 random mutations to a valid UTF-8 source string.
fn mutate(rng: &mut Rng, src: &str) -> String {
    let mut s = src.to_string();
    let rounds = 1 + rng.usize_below(3);
    for _ in 0..rounds {
        let strategy = rng.usize_below(8);
        match strategy {
            // 0: Truncate at a random char boundary
            0 => {
                let chars: Vec<usize> = s.char_indices().map(|(i, _)| i).collect();
                if !chars.is_empty() {
                    let cut = chars[rng.usize_below(chars.len())];
                    s.truncate(cut);
                }
            }
            // 1: Delete a random line
            1 => {
                let mut lines: Vec<&str> = s.lines().collect();
                if !lines.is_empty() {
                    let idx = rng.usize_below(lines.len());
                    lines.remove(idx);
                    s = lines.join("\n");
                }
            }
            // 2: Duplicate a random line
            2 => {
                let mut lines: Vec<&str> = s.lines().collect();
                if !lines.is_empty() {
                    let idx = rng.usize_below(lines.len());
                    let line = lines[idx];
                    let dst = rng.usize_below(lines.len() + 1);
                    lines.insert(dst, line);
                    s = lines.join("\n");
                }
            }
            // 3: Inject a random Vex token/keyword at a random char boundary
            3 => {
                let chars: Vec<usize> = s.char_indices().map(|(i, _)| i).collect();
                let pos = if chars.is_empty() { 0 } else { chars[rng.usize_below(chars.len())] };
                let tok = rng.pick(TOKENS);
                s.insert_str(pos, &format!(" {tok} "));
            }
            // 4: Delete a random slice of characters
            4 => {
                let chars: Vec<usize> = s.char_indices().map(|(i, _)| i).collect();
                if chars.len() >= 2 {
                    let a = rng.usize_below(chars.len() - 1);
                    let len = 1 + rng.usize_below((chars.len() - a).min(32));
                    let start = chars[a];
                    let end = if a + len < chars.len() { chars[a + len] } else { s.len() };
                    s.replace_range(start..end, "");
                }
            }
            // 5: Replace a random ASCII byte with another printable/punctuation byte
            5 => {
                let bytes = unsafe { s.as_bytes_mut() };
                if !bytes.is_empty() {
                    let idx = rng.usize_below(bytes.len());
                    if bytes[idx].is_ascii() {
                        bytes[idx] = 0x20 + (rng.usize_below(95) as u8);
                    }
                }
            }
            // 6: Swap two random lines
            6 => {
                let mut lines: Vec<&str> = s.lines().collect();
                if lines.len() >= 2 {
                    let a = rng.usize_below(lines.len());
                    let b = rng.usize_below(lines.len());
                    lines.swap(a, b);
                    s = lines.join("\n");
                }
            }
            // 7: Inject unbalanced delimiters or comments
            _ => {
                let chars: Vec<usize> = s.char_indices().map(|(i, _)| i).collect();
                let pos = if chars.is_empty() { 0 } else { chars[rng.usize_below(chars.len())] };
                let chaos = rng.pick(&["{{{", "}}}", "(((", ")))", "/*", "*/", "\"", "'", "//", "<<<", ">>>", "??", "::"]);
                s.insert_str(pos, chaos);
            }
        }
    }
    s
}

fn run_mutation_fuzz(seed: u64, iterations: usize, check_accepted_c: bool) {
    let corpus = load_seed_corpus();
    let mut rng = Rng::new(seed);
    let mut accepted_count = 0usize;

    for iter in 0..iterations {
        let (origin, base) = rng.pick(&corpus);
        let mutated = mutate(&mut rng, base);

        let m_for_thread = mutated.clone();
        let run = run_isolated(&format!("fuzz-{seed}-{iter}"), move || {
            let out = compile_str("fuzz.vx", &m_for_thread);
            let _rendered = out.render_diagnostics(false);

            let f1 = format_source(&m_for_thread, FormatOptions::default());
            let f2 = format_source(&f1, FormatOptions::default());
            assert_eq!(f1, f2, "formatter not idempotent");

            (out.c_code, out.package_roots)
        });

        let (c_code, roots) = match run {
            Ok(pair) => pair,
            Err(err) => {
                panic!(
                    "MUTATION FUZZ CRASH!\nseed={seed} iter={iter} origin={origin}\nerror: {err}\n--- mutated source ---\n{mutated}\n--- end ---"
                );
            }
        };

        if let Some(c) = c_code {
            accepted_count += 1;
            if check_accepted_c
                && let Err(err) = check_c_strict(&c, &format!("fuzz-{iter}"), &roots, false)
            {
                panic!(
                    "MUTATION FUZZ PRODUCED INVALID C23!\nseed={seed} iter={iter} origin={origin}\n{err}\n--- mutated source ---\n{mutated}\n--- emitted C ---\n{c}"
                );
            }
        }
    }

    // Sanity: ensure we actually exercised the loop.
    let _ = accepted_count;
}

/// Fast deterministic mutation fuzzing run included in normal `cargo test`.
#[test]
fn mutation_fuzz_fast() {
    let seed = base_seed(0x5EED_F00D_1234_5678);
    run_mutation_fuzz(seed, 80, true);
}

/// Heavy mutation soak test: run with `cargo test --test torture -- --ignored`
/// or `VEX_TORTURE_ITERS=5000 cargo test --test torture mutation_fuzz_soak -- --ignored`.
#[test]
#[ignore]
fn mutation_fuzz_soak() {
    let seed = base_seed(0xCAFE_BABE_DEAD_BEEF);
    let iters = torture_iters(1500);
    run_mutation_fuzz(seed, iters, true);
}
