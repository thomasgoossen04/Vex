# Custom module kinds (`clib module x;`, `safe module x;`, `gc module x;`, `compute module x;`) — spec/20-module-kinds.md

Files: `src/module_kinds.rs` (registry, emitter build cache, protocol, `attach_kind`, `apply`), `src/module_ir.rs`
(ModuleIR v4 text), `src/subset.rs` (policy checker), `std/src/emit.vx` (Vex-side API), `std/emitters/<kind>/main.vx`
(std kinds: `clib`, `safe`, `gc`, `compute`), `std/src/clib.vx` (`@c_name` prelude), `std/src/gc.vx` + `std/src/vx_gc.h`
(GC runtime), `std/src/compute.vx` + `std/src/vx_compute.h` (OpenCL + CUDA dynamic compute runtime).

## Flow
1. Parser: `Ident` before `module` -> `Module::kind`.
2. `driver::load_program` queues each parsed module with a kind keyword in `pending_kinds`; whenever the import
   queue drains it calls `KindRegistry::prefetch` on the batch (builds all missing emitters in parallel via
   `parallel_map`), then `module_kinds::attach_kind` per module: resolves the keyword (E0950 unknown, E0951 build
   failure) and inserts the kind's prelude `Import` decl at the front of the module (skipped if already imported).
   The inserted import is queued on its own (`(module, Some(decl))`), as the module's other imports were already
   scanned.
3. `driver::load_with_kinds`: if a used kind declares `defines` the config lacks (gc -> `VEX_GC`), the whole program
   is reloaded with them (fresh SourceMap/AstPool/Diagnostics) so `@if(define(..))` sees them in every module.
4. After `analyzer::analyze`, `module_kinds::apply`: `subset::check` per module, `ReplaceC` -> `Sema::replaced_modules`
   (+ E0954 for uses from other files), then (builds only, not LSP) `module_ir` -> `run_emitter` -> diagnostics
   (E0953/W0004), `link_name` -> `rename_symbol` rewrites `c_name` in Sema, `c` snippets -> `Sema::kind_c_snippets`
   (spliced into generated C in both unity and split builds), files -> `Output::kind_files`.
5. `vex build` writes kind files next to the exe; `vmm build` into `target/<profile>/`.

## Emitter builds
- An emitter is compiled with `CompileConfig { no_kinds: true, release: true }` using the config's toolchain when
  native, else `Toolchain::detect_default()` (always a host binary, also when cross-compiling the program).
  Its C is compiled at `-O0` (a `cflags` override): the `gpu` emitter is ~1 MB of C, ~2.9 s at `-O2` vs ~0.6 s at
  `-O0`, while running an emitter takes milliseconds either way. Cold `ui_docs` builds (`gpu` + `ui_shader`)
  went from ~5.8 s of emitter builds to ~0.65 s (parallel + `-O0`).
- Cache: `$VEX_HOME/cache/emitters/<kind>-<fnv(C code + toolchain tag + vex version)>/emitter` + `describe.txt`.
  Temp files use pid + atomic counter and are renamed into place (parallel tests share one pid!).
- Per-process memo keyed by (entry file, toolchain tag): an edited project emitter is only picked up by a new
  process (LSP restart).

## Protocol (version 4)
A reference to another module's immutable global is lowered as its initializer; a `func` expr line ends with
`<n> <type ids>`, the type arguments of a generic instance (`ExprIR.args`). Tokens are whitespace separated; strings are `<len>:<bytes>` (may contain spaces/newlines). `describe` ->
`vexkind 4`, `mode`, `policy <flag> 0|1`, `deny <s>`, `prelude <s>`, `define <s> <s>`, `end`. `run` reads `vexir 4`
(`module`, `define` lines from build defines / `vmm.toml`, `type` table lines, flat `expr` and `stmt` pools,
`struct`/`enum`/`func` (with `body` stmt index)/`global` (with `init` expr index) records each followed by attributes)
and answers `vexout 4` with `diag error|warning <file> <start> <end> <s>`, `file <s> <s>`, `link <s> <s>`, `c <s>`,
`end`. Keep `std/src/emit.vx` and the Rust side in sync (`PROTOCOL_VERSION`).

## `safe` kind (added 2026-12-11)
- `EmitMode.COnly`, no prelude, no defines: the emitter only answers `describe`; everything is in `subset.rs`.
- Policy: `allow_pointer_casts`, `allow_raw_slices`, `allow_c_import`, `allow_ctx_writes` off; the exception flags
  `allow_pointer_to_int`, `allow_plain_c` and `local_arenas_only` on; `deny` the arena / fixed-buffer allocators
  and `std.thread.*` (`thread.spawn(alloc, f, &local)` + `detach()` passes summaries as local, since the C call is
  trusted). Language threads (`scope`/`spawn`, `parallel for`) stay allowed (no GC to protect).
- Exception flags are off in `permissive()` and in Rust's `SubsetPolicy::default()`, so older kinds keep their
  meaning (gc still rejects `p as usize`) and no protocol bump was needed (an unknown flag is still an error).
- `allow_plain_c`: `@c_import` decls pass; each `Res::Func` without a module / `Res::CValue` must be plain data by
  `Sema::is_plain_data` (C records via `CHeader::is_plain_data`, which walks the record's field spellings: any
  `*`, `(`, `union` or unknown name fails). Variadic C functions are rejected.
- `local_arenas_only`: `Arena` type expressions only as a `Var` binding type (`Mut` wrapper included); an
  `Arena`-typed expression only as the receiver of `alloc`/`alloc_slice`/`reset`/`destroy` on a local, as
  `Arena.create(..)`, or as the target of `local = Arena.create(..)` (prepass fills `Checker::arena_ok`);
  `Arena*` expressions (`&a`) and `ctx.temp` (`Res::Ctx` of the built-in `temp`) are rejected. That keeps every
  reset/destroy visible to the analyzer's arena origins.
- `std.mem.bytes_of` / `bytes_of_mut` / `cast_slice` / `cast_slice_mut` are the checked replacements; `cast_slice`
  uses the `plain` generic bound (`TypeParamInfo::plain`, `Binder::is_plain`), which is separate from the
  `eq < ord < num` operator-bound order.
- Considered, not done: a quarantine-and-sweep heap that would make heap use-after-free safe without a GC
  (it could absorb the `gc` kind), and making `safe` the default kind.

## `compute` kind (OpenCL & CUDA)
- `EmitMode.ReplaceC`, `prelude: "std.compute"`. Disallows `@c_import`, pointer casts, `@slice`, recursion, `Arena`,
  `ctx`, CPU threads, tagged unions, interfaces.
- Backend is chosen by `COMPUTE_BACKEND` define (`vmm.toml` `[compute] backend = "opencl" | "cuda"` or `-D COMPUTE_BACKEND=cuda`),
  defaulting to `"opencl"`.
- Emits `<c_prefix>.cl` or `<c_prefix>.cu` via `add_file` AND embeds + registers the source via `add_c` using a
  `__attribute__((constructor))` calling `vx_compute_register`.
- Slice params `T[]` / `mut T[]` lower to `(__global [const] T* name__vx_ptr, ulong name__vx_len)` (OpenCL) or
  `([const] T* name__vx_ptr, vx_u64 name__vx_len)` (CUDA), matching `Kernel.push_buf` on the host.
- `vx_compute.h` dynamically loads `libOpenCL` and `libcuda` + `libnvrtc` via `dlopen`/`LoadLibrary` using `memcpy`
  for ISO C23 `-pedantic` cleanliness; zero compile-time GPU SDK dependency.

## Remaining / future work
- Emitter sandboxing.
