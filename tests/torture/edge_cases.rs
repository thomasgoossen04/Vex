//! Programmatic adversarial & scale edge-case tests:
//! - Deep nesting (expressions, blocks, if/else chains, structs, generics, defers)
//! - Scale tests (hundreds of structs/functions/locals/match arms)
//! - Lexer/parser adversarial inputs (unterminated literals, weird operator sequences, unicode, NULs)
//! - Formatter idempotence & non-panicking on adversarial inputs
//! - LSP `analyze_for_lsp` non-panicking on broken/partial inputs

use crate::{build_and_run_checked, check_c_strict, compile_str, run_isolated};
use std::path::{Path, PathBuf};
use vex::driver::{CompileConfig, analyze_for_lsp};
use vex::fmt::{FormatOptions, format_source};

#[test]
fn deeply_nested_expressions_and_blocks() {
    // 64-deep parenthesized arithmetic + 48-deep nested blocks with shadowing + 64-branch if/else chain.
    let mut src = String::from("module deep;\nint main() {\n");

    // Parenthesized expression
    src.push_str("    int p = ");
    for _ in 0..64 {
        src.push('(');
    }
    src.push('1');
    for i in 0..64 {
        src.push_str(if i % 2 == 0 { " + 1)" } else { " - 0)" });
    }
    src.push_str(";\n");

    // Nested blocks with shadowing
    src.push_str("    mut int acc = p;\n");
    for i in 0..48 {
        src.push_str(&format!("    {{ int s = {i}; acc += s;\n"));
    }
    for _ in 0..48 {
        src.push_str("    }\n");
    }

    // Long if / else if chain
    src.push_str("    mut int branch = 0;\n");
    for i in 0..64 {
        let kw = if i == 0 { "if" } else { "else if" };
        src.push_str(&format!("    {kw} (acc == {i}) {{ branch = {i}; }}\n"));
    }
    src.push_str("    else { branch = 999; }\n");
    src.push_str("    assert_eq(branch, 999);\n");
    src.push_str("    return 0;\n}\n");

    let out = compile_str("deep.vx", &src);
    let c = out
        .c_code
        .as_deref()
        .unwrap_or_else(|| panic!("deep nesting failed:\n{}", out.render_diagnostics(false)));
    check_c_strict(c, "deep-nesting", &out.package_roots, true)
        .unwrap_or_else(|e| panic!("C23 check failed:\n{e}"));
    build_and_run_checked(&out, "deep-nesting-run")
        .unwrap_or_else(|e| panic!("runtime check failed:\n{e}"));
}

#[test]
fn large_module_scale_structs_funcs_and_match() {
    // 150 structs, 150 functions, 128-variant enum with exhaustive match.
    let mut src = String::from("module big;\n");

    for i in 0..150 {
        src.push_str(&format!("struct S{i} {{ pub int a; pub i64 b; }}\n"));
    }
    for i in 0..150 {
        src.push_str(&format!("int f{i}(S{i} s) {{ return s.a + (s.b as int) + {i}; }}\n"));
    }

    src.push_str("enum BigEnum {\n");
    for i in 0..128 {
        if i % 3 == 0 {
            src.push_str(&format!("    V{i} {{ int x }},\n"));
        } else {
            src.push_str(&format!("    V{i},\n"));
        }
    }
    src.push_str("}\n");

    src.push_str("int eval_big(BigEnum e) {\n    match (e) {\n");
    for i in 0..128 {
        if i % 3 == 0 {
            src.push_str(&format!("        BigEnum.V{i} {{ x }} => return x + {i},\n"));
        } else {
            src.push_str(&format!("        BigEnum.V{i} => return {i},\n"));
        }
    }
    src.push_str("    }\n}\n");

    src.push_str("int main() {\n    mut int total = 0;\n");
    for i in 0..150 {
        src.push_str(&format!("    total += f{i}(S{i} {{ a: 1, b: 2 }});\n"));
    }
    src.push_str("    total += eval_big(BigEnum.V0 { x: 10 });\n");
    src.push_str("    total += eval_big(BigEnum.V127);\n");
    src.push_str("    assert(total > 0, \"expected positive total\");\n");
    src.push_str("    return 0;\n}\n");

    let out = compile_str("big.vx", &src);
    let c = out
        .c_code
        .as_deref()
        .unwrap_or_else(|| panic!("large module failed:\n{}", out.render_diagnostics(false)));
    check_c_strict(c, "large-module", &out.package_roots, false)
        .unwrap_or_else(|e| panic!("C23 check failed:\n{e}"));
    build_and_run_checked(&out, "large-module-run")
        .unwrap_or_else(|e| panic!("runtime check failed:\n{e}"));
}

#[test]
fn many_defers_in_one_block() {
    let mut src = String::from("module defers;\nint main() {\n    mut int x = 0;\n    {\n");
    for i in 1..=64 {
        src.push_str(&format!("        defer x += {i};\n"));
    }
    src.push_str("    }\n    assert_eq(x, 2080);\n    return 0;\n}\n");

    let out = compile_str("defers.vx", &src);
    let c = out
        .c_code
        .as_deref()
        .unwrap_or_else(|| panic!("many defers failed:\n{}", out.render_diagnostics(false)));
    check_c_strict(c, "many-defers", &out.package_roots, true)
        .unwrap_or_else(|e| panic!("C23 check failed:\n{e}"));
    build_and_run_checked(&out, "many-defers-run")
        .unwrap_or_else(|e| panic!("runtime check failed:\n{e}"));
}

#[test]
fn adversarial_lexer_parser_and_lsp_never_panic() {
    let cases: &[(&str, &str)] = &[
        ("empty", ""),
        ("whitespace", "   \t\r\n  \n"),
        ("comments_only", "// hi\n/* block */"),
        ("unterminated_block_comment", "module m; /* unclosed"),
        ("unterminated_string", "module m; int main() { string s = \"abc"),
        ("unterminated_escape", "module m; int main() { string s = \"\\"),
        ("unterminated_char", "module m; int main() { char c = '"),
        ("unterminated_char_escape", "module m; int main() { char c = '\\"),
        ("nul_bytes", "module m;\0\0int main() {\0 return 0; }"),
        ("weird_ops", "module m; int main() { <<<>>>===!===&&||??..+=*=/=%=<<=>>=&=|=^=; }"),
        ("huge_int", "module m; int main() { u64 x = 999999999999999999999999999999999999999; return 0; }"),
        ("bad_hex", "module m; int main() { int x = 0xZZZ; int y = 0b222; return 0; }"),
        ("unclosed_parens", "module m; int main() { (((((((((((((((("),
        ("unclosed_braces", "module m; struct A { struct B { {{{{{{"),
        ("unclosed_generics", "module m; struct G<A<B<C<D<E<F"),
        ("unicode_chaos", "module m; int main() { string s = \"🦀🔥日本語\\n\\t\\0\"; return 0; }"),
        ("bad_attrs", "module m; @@@ @if( @embed( @c_import( @cpp_import( @slice("),
        ("recursive_type", "module m; struct Loop { Loop inner; } int main() { return 0; }"),
        ("mutual_recursive_type", "module m; struct A { B b; } struct B { A a; } int main() { return 0; }"),
        ("self_referential_const", "module m; int A = B; int B = A; int main() { return A; }"),
        ("duplicate_everything", "module m; struct S { int x; int x; } struct S { int y; } int f() { return 1; } int f() { return 2; }"),
        ("dangling_keywords", "module; import; struct; enum; interface; pub; mut; defer; match; parallel; scope; spawn;"),
        ("extreme_angles", "module m; int main() { var x = a < b < c < d > e > f > g; return 0; }"),
        ("deep_unclosed_expr", "module m; int main() { int x = 1 + 1 + 1 + 1 + 1 + 1 + ; }"),
    ];

    for &(name, src) in cases {
        let src_owned = src.to_string();
        let res = run_isolated(&format!("adv-{name}"), move || {
            let out = compile_str("adv.vx", &src_owned);
            let _rendered = out.render_diagnostics(false);

            // Formatter must not panic and must be idempotent even on garbage.
            let f1 = format_source(&src_owned, FormatOptions::default());
            let f2 = format_source(&f1, FormatOptions::default());
            assert_eq!(f1, f2, "formatter not idempotent on `{name}`");

            // LSP analysis must not panic either.
            let entry = PathBuf::from("adv.vx");
            let s2 = src_owned.clone();
            let read = move |p: &Path| if p == entry.as_path() { Some(s2.clone()) } else { None };
            let _lsp = analyze_for_lsp(Path::new("adv.vx"), &read, &CompileConfig::default());

            // If the compiler somehow accepted it, emitted C must still be valid C23.
            if let Some(c) = out.c_code {
                check_c_strict(&c, &format!("adv-{name}"), &out.package_roots, false)
                    .unwrap_or_else(|e| panic!("accepted adversarial `{name}` emitted invalid C:\n{e}\n{c}"));
            }
        });
        res.unwrap_or_else(|e| panic!("adversarial case `{name}` failed: {e}"));
    }
}

#[test]
fn extreme_recursion_depth_does_not_stack_overflow() {
    // 256 nested parens / 256 nested blocks — must either compile cleanly or emit a clean diagnostic,
    // never crash with stack overflow.
    let mut parens = String::from("module rec;\nint main() { int x = ");
    for _ in 0..256 {
        parens.push('(');
    }
    parens.push('1');
    for _ in 0..256 {
        parens.push(')');
    }
    parens.push_str("; return x; }\n");

    let res = run_isolated("deep-parens-256", move || {
        let out = compile_str("rec.vx", &parens);
        let _ = out.render_diagnostics(false);
        if let Some(c) = out.c_code {
            check_c_strict(&c, "deep-parens-256", &out.package_roots, false)
                .unwrap_or_else(|e| panic!("invalid C on 256 parens:\n{e}"));
        }
    });
    res.unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn integer_boundary_literals_and_casts() {
    let src = r#"
module boundaries;

int main() {
    i8 a = -128;
    i8 b = 127;
    u8 c = 255;
    i16 d = -32768;
    u16 e = 65535;
    i32 f = -2147483647 - 1;
    i32 g = 2147483647;
    u32 h = 4294967295;
    i64 i = -9223372036854775807 - 1;
    i64 j = 9223372036854775807;
    u64 k = 18446744073709551615;
    assert_eq(a as int, -128);
    assert_eq(b as int, 127);
    assert_eq(c as int, 255);
    assert_eq(d as int, -32768);
    assert_eq(e as int, 65535);
    assert(f < g, "i32 min < max");
    assert(h > 0, "u32 max");
    assert(i < j, "i64 min < max");
    assert(k > 0, "u64 max");
    return 0;
}
"#;
    let out = compile_str("boundaries.vx", src);
    let c = out
        .c_code
        .as_deref()
        .unwrap_or_else(|| panic!("boundaries failed:\n{}", out.render_diagnostics(false)));
    check_c_strict(c, "boundaries", &out.package_roots, true)
        .unwrap_or_else(|e| panic!("C23 check failed:\n{e}\n{c}"));
    build_and_run_checked(&out, "boundaries-run")
        .unwrap_or_else(|e| panic!("runtime check failed:\n{e}"));
}
