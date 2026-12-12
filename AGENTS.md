# Vex

Vex is a procedural, data-oriented systems/game language. This repo is its compiler, written in Rust:
it transpiles `.vx` sources to clean C23 and builds native or cross-compiled binaries with
`zig cc` (default, auto-downloaded) or system `clang`/`gcc` (`src/toolchain.rs`). It also ships
`vmm` (the Vex module manager), `vexup` (the toolchain manager) and `vex lsp` (language server; editor
plugins in `editors/`).

- `spec/` is the language specification and the source of truth: one Markdown chapter per topic, compiled
  into the binary (`src/doc/spec.rs`) and shown by `vex docs`. Every ```vex block in it must compile
  (`cargo test spec_`); compiler internals belong in `docs/internals/`, not in the spec.
- `src/`: lexer → parser → binder → analyzer → C emitter, driven by `driver.rs`; `c_import.rs`
  imports C headers via clang's JSON AST; `toolchain.rs` owns every C compiler invocation.
- `std/`: the standard library; `pkgs/`: opt-in packages (`gpu`, `ecs`).
- `examples/`: sample programs, one vmm project each (`examples/<name>/src/main.vx`, tests build them all);
  `tutorial/`: guided tutorial lessons compiled into `vex docs` (keep their snippets compiling via
  `cargo test tutorial_`; `docs/tutorial.md` is the index).
- `scripts/`: `bump-version.sh`, `package.sh` (release archives), `build-docs.sh` (the GitHub Pages site).
- `.github/workflows/`: `release.yml` (manual, owner-only: version bump, tag, release archives, GitHub Release,
  Pages; runs no tests) and `ci.yml` (the test suite on Linux x86_64/arm64 and macOS, manual only).

## Before you start

1. Read `CONTRIBUTING.md`: its rules (spec is the source of truth, index-based AST, pass separation, clean
   generated C, skill sync) override general habits.
2. Look up how a subsystem works in `docs/internals/` before reading its code or designing a change to it,
   and update the note when you change how the subsystem works. Search for existing functions before
   writing new ones.
3. Build and test with the `build-and-test` skill (`.agents/skills/build-and-test/SKILL.md`); nothing
   runs the tests automatically, so run `./test.sh` (at least `--quick`) before finishing.

## Keep the `writing-vex` skill in sync

`.agents/skills/writing-vex/SKILL.md` is everything an agent needs to write `.vx` code. Any change that
affects how Vex code is written (syntax, semantics, types, built-ins, diagnostics, std API, CLI) must update
that skill in the same change, next to `spec/`. Verify any snippet you add with `vex check`.

For desktop GUI work also read `.agents/skills/building-vex-desktop-apps/SKILL.md`. Follow any user-specified UI reference first.

## Documentation comments

Document new and changed compiler items with `///` doc comments. In `std/` and `pkgs/`, `///` comments are the
user-facing docs rendered by `vex docs`, and every ```vex block in them is a doc test (`vmm test --doc`).

## Clean up stray files

Before finishing, delete files your commands left in the repo (e.g. `a.out` from compiler probes, scratch
`.c`/`.o` files); run such probes in a scratch directory, never in source directories.
