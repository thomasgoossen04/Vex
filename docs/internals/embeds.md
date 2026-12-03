# Embedded files: `@embed` / `@embed_dir` (spec/18-embedded-files.md)

Flow (IO stays out of binder/emitter):
1. parser: `@embed("p"[, align: N])` / `@embed_dir(...)` → `ExprKind::Embed { path, align, dir }` (`Parser::embed_args`).
2. driver: `embed::resolve_all(ast, sources, embed_roots, diags)` after module loading, before binding (both `compile_project` and `analyze_for_lsp`). Keys are `(span.file_id, path, dir)` so generic clones (same span) hit the same entry. Files are deduplicated by absolute normalized path.
3. binder (`binder/embed.rs`): context typing — `string` only when `expected == Some(STRING)`, else read-only `u8[]`; dir → `EmbedFile[]` (built-in struct `vx_EmbedFile`, nameable as `EmbedFile` like `FieldInfo`). Raises `EmbedFile::align`, records `Sema::embed_uses`, pushes `utf8_uses`. Unresolved keys → `Type::Error` silently (driver already reported). `is_const_expr` accepts embeds (global initializers).
4. driver: `embed::check_utf8` (reads only string-typed files) → E0852; for `EmbedPaths::Inline` `embed::load_data`.
5. analyzer: embeds have `Origin::Global`.
6. emitter `emit_embeds` before globals: `[[maybe_unused]] static alignas(N) const uint8_t vx_embed_<i>[] = {\n#embed "path" suffix(,)\n    0\n};` — `suffix(,)` makes empty files work; trailing NUL not counted in len. Values: `{ .ptr = vx_embed_i, .len = N }` (compound literal outside `const_ctx`).

Package root (Zig-style, E0851): longest of entry dir / `package_roots` containing the source file, widened to its parent if that parent has `vmm.toml` (so `assets/` beside `src/` works). Lexical check only (symlinks not resolved). Absolute paths rejected.

Paths in C: builds absolute; `vex emit` relative to `-o`'s dir or cwd; `vmm emit` relative to `target/<profile>/`; `--standalone` inlines hex bytes. vmm fingerprint hashes path+len+mtime of `Output::embedded`.

Gotchas: `#embed` needs clang ≥ 19 / gcc ≥ 15 (pinned zig 0.17.1 is fine; no version check in toolchain.rs yet). The binder never reads files; keep it that way.
