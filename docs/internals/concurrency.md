# Context & concurrency implementation (spec/16-concurrency.md)

Files: `src/binder/concurrency.rs` (typing), `src/analyzer.rs` (race rules), `src/c_emitter/concurrency.rs`
(lowering + C runtime). AST: `DeclKind::Context`, `StmtKind::ParFor { kind, reduce, body }`,
`StmtKind::Scope`, `ExprKind::Spawn`. Types: `Type::Atomic/Mutex/Job`. Parser keywords are contextual:
`context {` at item start, `parallel for`, `scope {`, `spawn <ident>`; `ctx` is resolved in the binder
only when no local/item is named `ctx`.

## Binder
- `Sema::ctx_fields` (index 0 = built-in `temp`, `module: None`), `Res::Ctx(i)` on `ctx.x` / `ctx.m.x`
  (the `ctx` / `ctx.m` sub-expressions get `Res::Namespace`, so the analyzer skips them).
- `Sema::par_fors[stmt] = ParInfo { first_local, index_local, reduce }`. Locals declared inside the body
  have `LocalId >= first_local` — the emitter and analyzer use this id range to find captured outer locals.
- `Sema::spawns[expr] = SpawnInfo { func, scoped }`; `scoped` = lexically inside `scope` without crossing a
  `parallel for` body (`Binder::spawn_scopes` is reset there). The emitter's `scope_groups` stack must agree.
- `Sema::uses_threads` turns on the runtime, `-pthread`-needing includes and `_POSIX_C_SOURCE`.
- Depth convention: `ParFor` pushes a header scope then the body block (body locals at outer+2); `Scope` uses
  `scoped_stmt` (+2). The analyzer mirrors this (`ScopeFrame.depth = depth + 2`).

## Analyzer
- `ParFrame` stack → `par_write` (E0902) on assignments, `&mut`, mutable slicing/iteration, mut methods.
- `ScopeFrame.captures` (root local + path, `[]` = any index, `[3]`, `[0..5]` literal ranges) → E0903 at
  registration, E0904 via `capture_check` on later reads/writes, released by `job.wait()` on the job's local.
- New origins `Locked{key,epoch,depth}`, `ScopedJob`, `TempArena`. Lock keys are the receiver's source text.
- `defer` bodies are analyzed with epochs saved/restored (a deferred `unlock`/`reset` happens at block exit).

## Emitter / runtime
- `vx_context` struct after types; whole-program: `static thread_local vx_ctx`, `vx_temp_tls`, `vx_rt` defined
  right before functions (after vtables, so ctx initializers can name them). Split builds: externs + runtime
  functions in the header, definitions in `vx_data.c` (private globals named by ctx initializers get external
  linkage in `compute_external`).
- Lifted code (`vx_par_<stmt id>` + `vx_par_ctx_<id>`, `vx_spawn_<expr id>` structs/trampolines) is collected
  in `Emitter::lifted` and inserted before the enclosing function (or test). Captured locals are emitted as
  `(*vx_cap->x)` via `local_override`.
- `scope` = `vx_group` + `DeferScope::raw_exit` (`vx_group_wait`) emitted before the block's defers.
- Runtime: one queue under a mutex/condvar, workers claim chunks under the lock; `vx_job_wait` runs its own
  job's unclaimed chunks (never other jobs, so a frame never stalls on a long asset job); `vx_run_chunk`
  installs the job's ctx copy and a fresh `ctx.temp` mark. `VEX_WORKERS=0` → `vx_job_submit` runs inline.
- Atomic zero-init must be `0`/`false`/`nullptr`, not `{}` (C rejects brace-init of `_Atomic` scalars).
- Gotchas: read `j->flags` before `atomic_fetch_sub(&j->pending)` (the waiter may free the job right after);
  `Job` values are `vx_job*`, so bindings use east-const (`is_ptr_like`).

## Not done / later
- `RwLock<T>` (same design as `Mutex`), `parallel for` over `Pool<T>` (plain `for` cannot iterate pools
  either), `spawn { block }`, explicit pools, `@grain(n)`, user-defined reducers, a work-stealing
  scheduler (the current runtime is one locked queue, fine for tens of jobs per frame), checking calls
  from parallel bodies, `ctx.temp` size configuration (currently fixed 4 MiB).
