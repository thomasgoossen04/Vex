# Contributing to Vex

Thanks for helping out! This file covers building and testing the compiler, how the repository is laid out,
and the rules every change follows.

## Building and testing

You need Rust (edition 2024) and `clang` with C23 support on your `PATH`. `zig` 0.17.x is optional for the
tests, but it is the default C toolchain of `vex` and `vmm` (`vex toolchain install` downloads it).

```sh
cargo build                  # vex, vmm and vexup in target/debug/
cargo clippy --all-targets   # keep warning-free
cargo test                   # unit and end-to-end compiler tests
./test.sh                    # everything: the above plus the std test suite (zig, clang, static, cross-compiles)
./test.sh --quick            # build, clippy and the compiler tests only
```

CI (`.github/workflows/ci.yml`) runs the same checks on Linux (x86_64, arm64) and macOS for every pull request,
but running `./test.sh` (or at least `./test.sh --quick`) first saves you a round trip.
`.agents/skills/build-and-test/SKILL.md` has more detail (single-file runs, cross-compiling, testing the zig
download).

## Repository layout

- `src/`: the compiler: lexer → parser → binder → analyzer → C emitter, driven by `driver.rs`. Also `vmm`
  (package manager), `vexup` (toolchain manager), `vex fmt` and `vex lsp`.
- `spec/`: the language specification, one Markdown chapter per topic, compiled into `vex docs`.
- `std/`: the standard library; `pkgs/`: opt-in packages (`gpu`, `ecs`).
- `tutorial/`, `guides/`: guided lessons and guides, also compiled into `vex docs`.
- `examples/`: sample programs, one `vmm` project each.
- `editors/`: VS Code and Neovim plugins.
- `docs/internals/`: how the compiler and std are built: the pipeline, the analyzer, C lowering, the toolchain
  and more. Read the relevant note before changing a subsystem, and update it when you change how one works.
- `scripts/`: release and docs helpers (`bump-version.sh`, `package.sh`, `build-docs.sh`), used by the release
  workflow in `.github/workflows/release.yml`.

## Rules

These rules apply to every change.

### The spec is the source of truth

The language specification is `spec/`: one Markdown chapter per topic (`NN-slug.md`, listed in
`src/doc/spec.rs` `CHAPTERS`), compiled into the binary and shown by `vex docs`. Any change to syntax,
semantics, error codes, std-visible behaviour or the CLI must update the matching chapter in the same change;
new diagnostics get a unique code in `spec/23-diagnostics.md`.

The spec is user-facing: it holds no compiler internals (those go in `docs/internals/`, for example
`compiler-internals.md`). Every ```` ```vex ```` block must compile (`cargo test spec_`): use hidden `# ` lines for
setup, `compile_fail E0xxx` for error examples, and `ignore` only when a block cannot compile in a single file.
Link between chapters and from doc comments with `[text](spec:<slug>[/<section-slug>])`.

### Keep the `writing-vex` skill in sync

`.agents/skills/writing-vex/SKILL.md` is everything an AI agent needs to write Vex code. Every change that
affects how Vex code is written (syntax, semantics, types, built-ins such as `Arena`/`Pool`/`string.format`,
diagnostics and their usual fixes, the std API, the `vex`/`vmm` CLI) must update it in the same change, next
to `spec/`. Check any snippet you add with `vex check`. Pure compiler-internal refactors need no update.

### Index-based AST

The AST and type system use no `Box`, `Rc<RefCell<..>>` or lifetime parameters. All nodes (`Expr`, `Stmt`,
`Decl`, `TypeExpr`, `Module`) live in flat `Vec` pools in `AstPool`; resolved types live in `TypePool`. Nodes
refer to each other only through `Copy` `u32` id wrappers (`ExprId`, `StmtId`, `DeclId`, `TypeExprId`,
`ModuleId`, `TypeId`, `FuncId`, `LocalId`, `GlobalId`). Lists of ids inside nodes (`Vec<ExprId>`) are fine.
Semantic results go in side tables in `Sema` indexed by id, never back into the AST. This avoids
borrow-checker tangles and keeps the passes modular.

### Pass separation

Each module has one responsibility:

| Module | Responsibility |
|--------|----------------|
| `span.rs` | spans, `SourceMap` |
| `diagnostics.rs` | `Diagnostic` and ariadne rendering |
| `token.rs`, `lexer.rs` | tokens and lexing |
| `ast.rs`, `parser.rs` | the AST and the hand-written recursive-descent parser |
| `cfg.rs` | `@if` filtering |
| `types.rs` | `TypePool` |
| `c_import.rs` | importing C headers from clang's JSON AST |
| `embed.rs` | `@embed` / `@embed_dir` file IO |
| `toolchain.rs` | C compiler selection, zig download, targets, compile / AST-dump / incremental-build command lines |
| `binder.rs`, `binder/` | modules, imports, visibility, types, type checking, generics, reflection, concurrency |
| `analyzer.rs` | mutability, stack escape, arena/pool lifetimes, nullability, data races |
| `reach.rs` | tree shaking: reachable functions, globals and interface glue for the unity C output |
| `module_kinds.rs`, `module_ir.rs`, `subset.rs` | custom module kinds and subset policies |
| `c_emitter.rs`, `c_emitter/` | C23 output |
| `driver.rs` | the pipeline |
| `fmt.rs` | the formatter |
| `doc/`, `doctest.rs` | the HTML doc generator, the embedded spec, doc tests |
| `lsp*.rs` | the language server, its index and auto-import |
| `vmm.rs` | the package manager |
| `version.rs`, `vexup.rs` | versioning and the toolchain manager |
| `main.rs`, `bin/vmm.rs`, `bin/vexup.rs` | the CLIs |

New features add logic to the pass that owns it: don't type-check in the emitter or emit in the binder, and
never spawn a C compiler outside `toolchain.rs`.

### Generated C must be clean

The emitted C must compile with `clang -std=c23 -Wall -Wextra -pedantic` without warnings (unused variables
and parameters excepted), and equally under `zig cc` (the default toolchain, which bundles an older clang).
`clang_strict` in `src/tests.rs` enforces both with `-Werror` (the zig check runs when zig is found); keep it
that way when changing the emitter.

### Documentation comments

Document new and changed compiler items with `///` doc comments. `std/` and `pkgs/` are user-facing: their
`///` comments are rendered by `vex docs` and every ```` ```vex ```` block in them is a doc test
(`vmm test --doc`).

## Licensing of contributions

Unless you explicitly state otherwise, any contribution you intentionally submit for inclusion in Vex, as
defined in the Apache-2.0 license, is dual licensed under the MIT license ([LICENSE-MIT](LICENSE-MIT)) or the Apache License 2.0
([LICENSE-APACHE](LICENSE-APACHE)), at your option, without any additional terms or conditions.
