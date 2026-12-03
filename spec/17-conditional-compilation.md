# Conditional compilation

`@if(cond)` includes or leaves out code depending on the target, the build profile, features and
defines. Conditions are evaluated at compile time; the generated C contains only the active code.

```vex
@if(target.arch == "x86_64") {                         // a group of items
    pub void add4(mut f32[] a, f32[] b) {
        for (i in 0..4) { a[i] += b[i]; }
    }
} @else @if(target.arch == "aarch64") {
    pub void add4(mut f32[] a, f32[] b) {
        for (i in 0..4) { a[i] += b[i]; }
    }
} @else {
    pub void add4(mut f32[] a, f32[] b) {
        for (i in 0..4) { a[i] += b[i]; }
    }
}

@if(target.os == "windows") pub string NEWLINE = "\r\n";   // one item
@if(target.os != "windows") pub string NEWLINE = "\n";

void update() {
    @if(build.debug) { int checks = 3; } @else { int checks = 0; }   // no new scope:
    _ = checks;                                                     // `checks` is visible here
}
```

## Items

- `@if(cond)` guards the top-level item that follows it, or a `{ ... }` group of items. Groups chain with
  `@else @if(cond) { ... }` and `@else { ... }`. `@if` may nest.
- `@if` comes before every other attribute of the item: `@if(c) @Route("/") Resp f(..)`.
- A doc comment before a single guarded item documents that item; on a group it is warning W0003 (put it
  on the items inside).

## Statements

Inside a function body, `@if(cond) stmt` and `@if(cond) { stmts } @else ...` select statements. The
active branch is **spliced into the enclosing block** (no new scope): its declarations stay visible
after it and its `defer`s belong to the enclosing block.

## Module guards

```vex ignore
module platform.win32;
@if(target.os == "windows");          // the whole module exists only on Windows
```

`@if(cond);` directly after the `module` line guards the whole module (anywhere else it is E0863).
When it is false the module does not exist in this build: importing it is E0864 (guard the import too:
`@if(target.os == "windows") import platform.win32;`), and files that nothing imports (test roots,
editor roots) are skipped.

## Conditions

Conditions combine the keys below with `&&`, `||`, `!`, parentheses and comparisons against literals.
Anything else is E0860; an unknown key is E0861.

| Key | Type | Value |
|-----|------|-------|
| `target.os` | string | `"linux"`, `"windows"`, `"macos"`, `"freebsd"`, `"wasi"`, … |
| `target.arch` | string | `"x86_64"`, `"aarch64"`, `"riscv64"`, `"wasm32"`, … |
| `target.abi` | string | `"gnu"`, `"musl"`, `"msvc"`, `"none"`, … |
| `target.pointer_width` | int | 16, 32 or 64 |
| `build.debug`, `build.release` | bool | the profile (`--release`) |
| `build.test` | bool | building tests (`vex test`, `vmm test`, and the editor) |
| `vex.version` | string | the compiler version, `"<major>.<minor>.<patch>"` |
| `vex.major`, `vex.minor`, `vex.patch` | int | the parts of `vex.version` |
| `feature("name")` | bool | `--feature name` (`vex`), or `vmm.toml [features]` plus `--features` (`vmm`) |
| `define("NAME")` | bool / string / int | `-D NAME[=VALUE]` (value `1` when omitted) |

- Strings and booleans compare with `==` / `!=`, integers with all comparisons.
- `define("N")` alone is true when `N` is defined; `define("N") == "x"` or `define("N") >= 2` compares
  its value (an undefined name equals nothing).
- Comparing `target.os`, `target.arch` or `target.abi` with a value no target has (a typo) is E0862,
  with a suggestion. Under `vmm`, `feature("x")` with a feature not declared in any `vmm.toml` is E0865.

## Inactive code

Inactive code is parsed (syntax errors are still reported) but never bound, analyzed or emitted, so it
may name items, C headers and files that exist only on other targets. Editors show inactive regions
greyed out. `vex doc` documents every branch, with its condition.
