# Compiler internals

The language reference (`spec/`) is user-facing; these are the implementation notes behind it. See also [C lowering](c-lowering.md), [concurrency](concurrency.md), [embeds](embeds.md), [conditional compilation](conditional-compilation.md), [incremental builds](incremental-builds.md) and the [analyzer model](analyzer-model.md).

## Source modules

Rust crate `vex` (binary). AST and types use **no `Box`, `Rc<RefCell>` or lifetimes**: all nodes
live in flat `Vec` pools and are referenced by `Copy` ids.

| Module | Responsibility |
|--------|----------------|
| `span.rs` | `FileId`, `Span { file_id, start, end }` (byte offsets), `SourceMap` with UTF-16 line/column index |
| `diagnostics.rs` | `Diagnostic` (code, message, labels, notes, help) and ariadne rendering |
| `token.rs`, `lexer.rs` | source text → `Vec<Token>` |
| `ast.rs`, `parser.rs` | recursive descent with statement/trailing-dot recovery → `AstPool` (`ExprId`, `StmtId`, `DeclId`, `TypeExprId`, `ModuleId`; `@if` guards in `cfg_guards`) |
| `cfg.rs` | `@if` evaluation (`CfgEnv` from target, profile, features, defines); drops inactive items and statement branches before binding |
| `types.rs` | interned `Type`s in `TypePool` (`TypeId`) |
| `c_import.rs` | clang JSON AST → `CHeader` (functions, records, typedefs, values) with in-memory & disk cache |
| `toolchain.rs` | C toolchain selection (zig / clang / gcc), zig download, `--target` presets, compile & AST-dump commands, incremental per-unit builds with an object cache |
| `binder.rs` | modules, imports, visibility, type resolution, type checking → `Sema` side tables (`FuncId`, `LocalId`, `GlobalId`, `expr_ty`, `expr_res`, `method_calls`) |
| `binder/concurrency.rs` | `context` fields and `ctx` resolution, `atomic<T>` / `Mutex<T>` / `Job<T>` methods, `parallel for`, `scope`, `spawn` |
| `binder/generics.rs`, `binder/reflect.rs` | monomorphization (instances, unification, bounds), interfaces, function pointers; attributes, `@collect`, `@fields` |
| `embed.rs` | `@embed` / `@embed_dir` file IO: path resolution, package-root check, directory listing, UTF-8 check, inline data |
| `binder/embed.rs` | typing of `@embed` (`string` / `u8[]`) and `@embed_dir` (`EmbedFile[]`), `align:` |
| `analyzer.rs` | mutability, stack-escape and nullability analysis |
| `c_emitter.rs` | C23 code generation (defer lowering, method sugar, mangling); one translation unit, or one per module (spec/24-tooling.md) |
| `c_emitter/concurrency.rs` | `vx_context` / `vx_ctx`, the job runtime, lifted `parallel for` bodies, spawn sites, atomic / mutex / job lowering |
| `module_kinds.rs` | custom module kinds (spec/20-module-kinds.md): kind registry (std `emitters/` + `[module_kinds]`), emitter build cache, `std.emit` protocol, prelude injection, post-analysis pass (policy, emitter run, `link_name` renames, files) |
| `module_ir.rs` | lowers one module's declarations into the `ModuleIR` text emitters read |
| `subset.rs` | subset policy checker for module kinds (E0952, E0955; reachability and recursion with `check_reachable`) |
| `driver.rs` | pipeline: load modules (multi-package aware, `@if`-filtered) → import headers → resolve embeds → bind → analyze → emit |
| `vmm.rs` | package manager (`vmm.toml`, `vmm.lock`, path/git dependencies, `[c]`/`pkg-config`, content-hashed build cache) |
| `lsp_index.rs`, `lsp.rs` | span-to-node query index (`SpanIndex`) and JSON-RPC 2.0 Language Server (`vex lsp` / `vmm lsp`) |
| `lsp_imports.rs` | auto-import: index of importable public items (loaded and on-disk modules), `import` text edits |
| `fmt.rs` | Vex source formatter (`vex fmt` / `vmm fmt`) |
| `doc/`, `doctest.rs` | HTML documentation generator (`vex doc`, `vmm doc`), embedded `spec/` (`vex docs`), and doc tests (`--doc`) |
| `version.rs`, `vexup.rs`, `bin/vexup.rs` | automatic versioning (`build.rs`) and `vexup` toolchain manager / multicall shim |
| `main.rs`, `bin/vmm.rs` | `vex` compiler CLI and `vmm` package manager CLI (`clap`) |

Pipeline stops after the first phase that reports errors (parse, bind, analyze).
The binder is the only pass that adds AST nodes: generic function instances are deep clones of
their definition and instance / reflection structs get compiler-made decls (`Sema::synthetic_decls`,
skipped by the analyzer, which checks the generic definition instead).

## Lowering notes

- Lowering: one array per file, emitted before globals, using C23 `#embed`, plus a trailing NUL that
  is not counted in `len` (so `s.ptr` works as a C string):
  ```c
  [[maybe_unused]] static alignas(64) const uint8_t vx_embed_1[] = {
  #embed "/abs/path/assets/model.bin" suffix(,)
      0
  };
  const vx_slice_uint8_t main_WEIGHTS = { .ptr = vx_embed_1, .len = 48213120 };
  [[maybe_unused]] static const vx_EmbedFile vx_embed_dir_0[2] = {
      { .name = { (const uint8_t*)"basic.vert", 10 }, .data = { .ptr = vx_embed_0, .len = 28 } }, ...
  };
  ```
  Builds use absolute paths. `vex emit` writes paths relative to the output file's directory (the
  current directory when printing to stdout), `vmm emit` relative to `target/<profile>/`; `--standalone`
  writes the bytes as a hex initializer list instead (a self-contained `.c` file, slow for large files).
  `#embed` needs clang ≥ 19 or gcc ≥ 15 (the bundled zig is fine).
- Lowering: `cfg.rs` evaluates every guard once per build, right after a module is parsed (so
  inactive imports are never loaded), and removes inactive items from the module's item list;
  statement branches are spliced or dropped before binding.
- Lowering: the body is lifted into `static void vx_par_<id>(void* ctx, size_t chunk, size_t begin,
  size_t end)`; captured outer locals are reached through pointers in a `vx_par_ctx_<id>` struct;
  `vx_parallel_for(n, vx_par_chunks(n), &ctx, fn)` splits `n` iterations into at most
  `min(n, 4 * threads, 256)` chunks.
- Lowering: per spawn site a `vx_spawn_<id>` struct (job header, arguments, result), a trampoline
  and a start function; `scope` becomes a `vx_group` and `vx_group_wait`.
- Lowering: `typedef struct mod_I_VTable` with one function pointer per method (`void* self` first),
  per conformance a `[[maybe_unused]] static` thunk per method that casts `self` back
  (`mod_S__mod_I__area`) and a `static const mod_I_VTable mod_S__mod_I__vtable`. A call `s.area()`
  becomes `mod_I__area(s)`, a `static inline` dispatcher `return self.vtable->area(self.instance);`.
  `&c` → `I` is `(mod_I){ .instance = (void*)(&c), .vtable = &mod_S__mod_I__vtable }`.
- Lowered to a spin lock that yields to the OS after 64 failed attempts (`vx_mutex_T_lock`, ...).
- Implemented in the C prelude (only when used): pthreads on POSIX (`_POSIX_C_SOURCE 200809L`),
  Win32 threads with `SRWLOCK`/`CONDITION_VARIABLE` on Windows. A panic in a job aborts the process.
- Each module may declare `[pub] context { Type name [= init]; ... }` blocks at the top level. All
  fields of all loaded modules form one struct `vx_context`, lowered as
  `thread_local vx_context vx_ctx` (one copy per thread) with `.<module c prefix>_<name>` members.
- Strings: literals are emitted as `VX_STR("...")` (null-terminated); `s[i]` → `vx_string_at`, `==` → `vx_string_eq`.
- Slices: `mut T[] → T[]` lowers to `vx_slice_T_from_mut(x)` (an inline helper per element type, so `x` is evaluated once); `@slice(p, n)` → `(vx_slice_T){ .ptr = p, .len = (size_t)(n) }`; bounds checks `vx_bounds_check` / `vx_slice_check` are unconditional (also in release).
- Types: `T[N]` → `typedef struct { T data[N]; }`, slices `{ const T* ptr; size_t len; }`, `Arena` → `vx_arena { buf, cap, len }`, `Pool<T>` → `vx_pool_T` (growing arrays + generations + free list), `Handle<T>` → `vx_handle_T { uint32_t index; uint32_t generation; }`, `atomic<T>` → `_Atomic(T)`, `Mutex<T>` → `vx_mutex_T { _Atomic(uint32_t) state; T value; }`, `Job<T>` → `vx_job*`, function pointers → `typedef R (*vx_fn_N)(A, B);`.
- Pointer casts to integers: `(size_t)(uintptr_t)p` / `(ptrdiff_t)(intptr_t)p`. Empty structs get one `char vx_empty;` member.
- Simple enums → `typedef enum mod_E : int32_t`; tagged unions → struct with a `tag` enum and a union of variant structs.

## Analyzer passes (`src/analyzer.rs`)

Runs on the typed AST before C emission.

1. **Mutability**: assignment to non-`mut` bindings/globals, mutation through read-only
   pointers, `&mut` of immutable places, mutating methods on immutable receivers.
2. **Stack escape**: every pointer value carries an origin — `Stack{local, depth}`, `Global`,
   `External` (params, call results). Errors on returning a stack pointer (also through locals and
   struct values) and on storing a stack pointer into a place that outlives it (globals, data behind
   parameters/external pointers, or variables declared in an outer block).
   Origins `Arena{arena_local, epoch, depth}` and `PoolTemp{pool_local, epoch}` are tracked for arenas and pools.
   `Locked` (Mutex lock pointers), `ScopedJob` (`Job` of a scoped spawn) and `TempArena` (`ctx.temp`
   memory inside a `parallel for`) carry a depth like stack pointers. Deferred statements do
   not invalidate (reset/unlock) pointers used by the statements that follow the `defer`.
   Known limitation: a callee may store a pointer parameter into another parameter's pointee; this
   needs lifetime annotations and is not caught yet.
3. **Arena & Pool lifetime tracking**: no returning or storing pointers/slices/strings from a local
   `Arena` into longer-lived places (`E0598`), no using arena pointers after `arena.reset()` / `destroy()`
   (`E0591`), and no storing or keeping temporary `Pool<T>` pointers across pool mutations (`E0595`).
4. **Nullability**: no dereference / field access / method call on `T?` without unwrapping.
4b. **Data races**: `parallel for` body writes (E0902), spawn captures and later uses
   (E0903, E0904), detached spawn borrows (E0911), lock pointers (E0912); see `spec/16-concurrency.md`.
5. **Definite initialization**: immutable locals/globals need initializers; `mut` ones
   are zero-initialized. Fixed-array bounds checks [planned].

Also checked by the binder: missing `return` in non-`void` functions (E0318), unreachable code
after `return`/`break`/`continue` (warning W0001).

## Incremental build layout

Debug builds (`vex build` / `vex run` without `--release`, `vmm build` / `vmm run`) emit one C file per
Vex module instead of one translation unit, and compile only what changed:

- `<name>.h` (`vx_program.h` for `vex`): includes, prelude, every type definition, interface
  dispatchers, and `extern` declarations / prototypes of everything shared between units: public
  functions and globals, vtables, embedded data, reflection tables.
- `<module c prefix>.c` per module with code: its globals, private prototypes, interface thunks and
  vtables of its structs, and its function bodies. Generic instances live in the unit of their
  generic. Private functions and globals stay `static` unless another unit names them (a generic
  instance resolving a bound method, a reflection table, an interface thunk), in which case they get
  external linkage.
- `vx_data.c`: embedded files, `@collect` / `@fields` tables, and the definitions of `vx_ctx` and the
  job runtime state (the header holds their `extern` declarations and the runtime functions).
  Private globals named in a context field initializer get external linkage.
- Each unit's object is cached in `obj/<unit>-<hash>.o`, keyed by the unit's code, the header, the
  compiler flags and toolchain/target (plus embedded files' size and mtime for `vx_data`), and rebuilt
  when a local C header it includes (from `-MMD`) is newer. Stale units compile in parallel; linking
  is skipped when no object changed. Editing a function body recompiles one unit; changing anything in
  the header (a public signature, any type) recompiles all units.
- Build directories: `$VEX_HOME/cache/build/<file stem>-<hash of path and target>/` for `vex`,
  `target/<profile>/build/` for `vmm`.
- Release builds keep one translation unit (best cross-module optimization) and test builds too;
  `vex emit` / `vmm emit` always print one translation unit.
