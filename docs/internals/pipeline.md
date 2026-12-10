# Compiler pipeline

`driver::compile(entry, read_fn, include_dirs)`:

1. `load_with_kinds` -> `load_program` (shared by compile and LSP; reloads once with module kind defines, see [`docs/internals/module-kinds.md`](module-kinds.md)): lex + parse the entry file (modules with a kind keyword go through `module_kinds::attach_kind` in batches when the import queue drains, building their emitters in parallel: kind + prelude import) into the shared `AstPool`, run `Cfg::filter_module` on it (drops `@if`-inactive items; module guard), then follow its active `import a.b;` to `<entry dir>/a/b.vx` (via a queue), verifying each file's `module` line; importing a guarded-out module is E0864. All modules share one pool; `module_by_path` maps dotted names to `ModuleId`. Finally `Cfg::filter_stmts` splices statement-level `@if` branches. See [`docs/internals/conditional-compilation.md`](conditional-compilation.md).
2. Stop if any parse/load errors.
3. `import_headers` / `import_cpp_headers`: for every distinct active `@c_import("h")` / `@cpp_import` header run `import_header_cached` once (clang `-Xclang -ast-dump=json` on stdin `#include "h"`). Distinct headers import **in parallel** via `import_each` → `parallel_map` (scoped threads, `available_parallelism`); results are re-paired with decls in declaration order. Disk cache (`CompileConfig::header_cache_dir`, key = header + toolchain tag + include dirs with the top header's mtime/size + flags; included headers are not tracked): `target/cache/c_headers` for vmm, `$VEX_HOME/cache/c_headers` for `vex` and for module-kind emitter builds. Before 2026-11-26 the emitter build had no disk cache, so every build of a `gpu module` project re-ran clang on ~14 emitter headers (~200 ms); the frontend itself (lex/parse/bind/analyze) is ~10 ms on the examples and was not worth threading.
3b. `embed::resolve_all` resolves `@embed`/`@embed_dir` paths (all embed file IO lives in `embed.rs`; see [`docs/internals/embeds.md`](embeds.md)); after binding `embed::check_utf8`.
4. `binder::bind(BindInput { ast: &mut ast, .. })` → `Sema`: collect items per module, resolve signatures (+ bounds, interfaces, attributes, `struct S : I` checks), check bodies (+ attribute uses); then monomorphization rounds that append cloned generic instances to the AST and check them; finally struct ordering and reflection tables. Stop on errors. See [`docs/internals/generics.md`](generics.md).
5. `analyzer::analyze` (mutability, stack escape, nullability; skips `Sema::synthetic_decls`). Stop on errors.
5b. `module_kinds::apply`: subset policy of custom-kind modules, emitter runs (files -> `Output::kind_files`, `link_name` renames in Sema). Stop on errors.
6. `c_emitter::emit` → one C23 translation unit (`compile_project`; release/test/emit), or `c_emitter::emit_split` → header + one unit per module (`compile_project_split`; debug builds, compiled by `Toolchain::build_incremental`, see [`docs/internals/incremental-builds.md`](incremental-builds.md)). Both go through `run_pipeline`.

`driver::compile_str` (tests only) compiles an in-memory single file.

## Language server

- `analyze_for_lsp` rebuilds the frontend and span index from the project sources and open buffer overlays.
  It continues after parse errors to support editor queries while typing.
- The stdio reader queues messages while the server is analyzing. Full-text edit notifications update
  overlays immediately and schedule an analysis after 50 ms without an edit. Open and save analyze
  immediately. Semantic requests flush pending edits before querying the snapshot.
- The server compares diagnostic lists against the last publication by URI. It sends changed lists
  and clears diagnostics for files that leave the snapshot.
- Header search starts in the entry directory, followed by package roots sorted by package name.
  The stable order lets repeated project resolutions reuse the same C and C++ header cache entries.
- Built-in method lookup passes an already checked receiver type to ordinary lookup. This keeps
  type-checking work linear in the length of a fluent method chain.
