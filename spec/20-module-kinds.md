# Module kinds

A word before `module` selects a **module kind**. A kind decides which subset of Vex the module may use
and what the compiler produces for it. The standard library provides four kinds — `clib`, `safe`, `gc`
and `compute` — and projects can define their own.

```vex ignore
clib module mylib;        // `<kind> module a.b;` instead of `module a.b;`
```

## `clib` modules

A `clib` module is a C library written in Vex: next to the normal C, the compiler writes a header
`<module>.h` declaring its `pub` items, so C programs can call it.

```vex ignore
/// Vector math for C callers.
clib module geom;

pub struct Point { pub f64 x; pub f64 y; }          // all fields pub: its layout is in the header
pub struct Polygon { Point[64] points; usize len; } // private fields: an opaque `geom_Polygon*` in C
pub enum Metric { Euclidean, Manhattan }

pub f64 distance(Point a, Point b, Metric m) {
    return 0.0;
}

@c_name("geom_polygon_area") pub f64 area(Polygon* self) {
    return 0.0;
}
```

- The header declares the `pub` items with their doc comments as `/** */` blocks: transparent structs
  (`pub` with only `pub` fields; fixed-array fields become C arrays), simple enums
  (`typedef int32_t geom_Metric;` plus constants), `extern` globals (`const` for immutable ones), opaque
  `typedef struct X X;` for structs that C only reaches through pointers, and function prototypes, with
  `extern "C"` guards for C++.
- Names are the [mangled C names](spec:c-interop/how-vex-looks-from-c) (`geom_distance`). `@c_name("name")`
  (from the implicit prelude `std.clib`) exports an item under another name.
- Exported signatures must be C-compatible (E0953 otherwise): primitives, `string` (`vx_string` by
  value), simple `pub` enums and transparent structs of this module by value, and pointers to C-compatible
  types or to any struct (an opaque handle). Slices, arrays by value, tagged unions, interfaces, function
  pointers, private types and structs of other modules are rejected. `main` is never exported (W0004).
- A `vmm` library package (`src/lib.vx` and no `src/main.vx`) builds into `target/<profile>/lib<name>.a`
  next to the headers of its `clib` modules, so C programs link it:
  `cc main.c -Itarget/debug target/debug/libgeom.a -lm`.

## `safe` modules

```vex ignore
safe module parser;

import std.mem;

struct Header { u32 magic; u32 count; }

u32 count_of(u8[] file) {
    Header[] h = mem.cast_slice<u8, Header>(file[0..8]);   // checked length and alignment
    return h[0].count;
}
```

The `safe` kind keeps manual memory management and threads, and rejects (E0952) the features through
which code in the module could forge a pointer, read past an object, or keep memory whose release the
compiler cannot see:

- `@slice` and pointer → pointer casts. Pointer → integer casts stay allowed (they only read an address).
  `std.mem` has checked replacements: `mem.bytes_of(&x)` / `mem.bytes_of_mut(&mut x)` view a value as
  bytes, and `mem.cast_slice<T, U>(xs)` / `cast_slice_mut` reinterpret a slice of
  [`plain`](spec:generics/the-plain-bound) values, panicking on a length or alignment mismatch.
- C functions and values unless their whole type is plain data: numbers, `bool`, enums, and arrays and
  structs of them (C structs included), not variadic. `@c_import` itself is allowed, so
  `rl.DrawCircle(x, y, r, color)` works while `cstr.strlen(s)` does not. Wrap other C calls in a normal
  module.
- An `Arena` other than a local variable used through its own methods: no `Arena` fields, parameters,
  globals or return types, no copying a local arena or taking its address, and no `ctx.temp`. The
  analyzer sees every `reset()` and `destroy()` of such an arena (E0591, E0598).
- Assigning `ctx` fields and `context` blocks (a callee could otherwise run with a replaced allocator),
  `std.mem.arena_allocator.*` / `std.mem.fixed_buffer_allocator.*`, and `std.thread.*`: a raw OS thread
  can outlive the stack memory handed to it. Start threads with `scope` / `spawn` or `parallel for`,
  which the compiler checks.

Everything else, including the analyzer's [safety checks](spec:safety-checks), applies as in any module.
Calls into normal modules are trusted, as with `gc`. What stays possible: heap use-after-free through
pointers stored in fields or copied across calls (only straight-line frees are tracked, E0589), bugs
in trusted code, and stack overflow. Use a `gc` module, or `Pool` handles, where heap lifetimes are
hard to follow.

## `gc` modules

```vex ignore
gc module app;

struct Node { int value; Node? next; }

Node? push(Node? head, int v) {
    return gc.new(Node { value: v, next: head });   // never freed by hand
}
```

The `gc` kind makes the code written in the module memory safe without manual frees:

- Memory comes from a garbage-collected heap: `gc.new<T>(value) -> mut T*` and `gc.new_slice<T>(n) ->
  mut T[]` (zeroed). Because the kind turns on the build define `VEX_GC`, every `HeapAllocator`
  allocation in the whole program (so the default `ctx.allocator` and all std collections, strings and
  formatting) comes from it too; `free` does nothing and `realloc` copies, so stale pointers never see
  reused memory.
- Its policy rejects (E0952) everything that could forge, dangle or overrun a pointer: `@c_import` and
  calling C, pointer casts (pointer → pointer and pointer → integer), `@slice`, `Arena` (and `ctx.temp`),
  assigning `ctx` fields and `context` blocks, threads (`parallel for`, `scope`,
  `spawn`, `atomic`, `Mutex`), and `std.mem.arena_allocator.*` / `std.mem.fixed_buffer_allocator.*`.
  The program may not use threads anywhere (E0955).
- Everything else keeps its normal checks: non-null pointers, bounds-checked indexing and slicing, zeroed
  locals, and the stack-escape rules (pointers to locals still may not escape).
- Calls into normal modules are trusted, like safe wrappers around unsafe code in other languages: the
  restrictions apply to the code written in `gc` modules.
- `std.gc` also offers `gc.collect()`, `gc.set_enabled(bool)` and `gc.stats()`; it is usable from normal
  modules too.
- The collector is conservative mark-and-sweep: roots are the collecting thread's registers and stack
  plus the program's writable data segments, and any word pointing into a block keeps it alive. A
  collection runs when the bytes allocated since the last one exceed the live heap (at least 1 MiB).
  Memory the collector does not scan (C `malloc`, `Arena`, other threads, `ctx`) does not keep GC
  blocks alive, which the policy above keeps `gc` code from relying on.

## `compute` modules

```vex ignore
compute module vadd;

pub struct Pair { pub i64 a; pub i64 b; }

@compute.kernel
pub void sum_pairs(Pair[] pairs, mut i64[] out) {
    usize i = compute.global_id(0);
    if (i < pairs.len) out[i] = pairs[i].a + pairs[i].b;
}
```

A `compute` module compiles data-parallel GPU kernels written in a restricted Vex subset to **OpenCL C**
(`.cl`, default) or **CUDA C** (`.cu`), writes the generated source next to the build output, and embeds it
in the program so CPU code can load and dispatch it through `std.compute`:

- **Prelude**: every `compute` module implicitly imports `std.compute` (as `compute`), providing
  `@compute.kernel`, work-item indexing (`global_id`, `global_size`, `local_id`, `local_size`,
  `group_id`, `num_groups`), `barrier()`, and 32/64-bit global atomics (`atomic_add_*`, `atomic_min_*`,
  `atomic_max_*`, `atomic_cas_*`).
- **Subset policy**: rejects (E0952) `@c_import`, pointer casts, `@slice`, recursion, `Arena`, `ctx`,
  CPU threads (`parallel for`, `scope`, `spawn`, `atomic`, `Mutex`), tagged unions and interfaces.
- **Kernels**: `@compute.kernel` functions must be `pub`, return `void`, and take only slices (`T[]`,
  `mut T[]`), primitives, simple enums or structs defined in the `compute` module (E0953 otherwise).
  The module uses `ReplaceC`: CPU code shares its `pub struct` / `pub enum` types directly, while calling
  its functions from CPU code is E0954.
- **Backend selection**: defaults to OpenCL. Select CUDA in `vmm.toml` or with `-D COMPUTE_BACKEND=cuda`:

  ```toml
  [compute]
  backend = "cuda"   # "opencl" (default) or "cuda"
  ```

  Both backends load their drivers dynamically at runtime (`libOpenCL` / `libcuda` + `libnvrtc`), so no
  GPU SDK headers or libraries are needed at compile time.
- **Host API (`std.compute`)**: `compute.open()` (or `compute.create_device(Backend.OpenCL | Backend.Cuda)`),
  `dev.load("vadd")`, `dev.alloc<T>(n)`, `dev.alloc_from<T>(slice)`, `buf.write(slice)`,
  `buf.read_into(mut slice)`, `prog.get_kernel("sum_pairs")`, `k.reset_args()`, `k.push_buf(&buf)`,
  `k.push_i32/u32/i64/u64/usize/f32/f64(v)`, `k.dispatch(global_x, local_x)`, `dev.name()`,
  `dev.backend_name()`, `dev.supports_f64()`.

## Custom kinds

A kind is an ordinary Vex program, an **emitter**, built on `std.emit`. The std kinds live in
`<std>/emitters/<kind>/main.vx`; a project maps its own in `vmm.toml`:

```toml
[module_kinds]
shader = { path = "../shader-kind" }   # an emitter package directory (src/main.vx or main.vx) or a .vx file
bind   = { package = "vex-bindgen" }   # the root of a dependency
```

An unknown kind is E0950. An emitter's `main` returns `emit.run(&mut k)` for a struct
`k : emit.ModuleEmitter` with three methods:

```vex ignore
KindInfo info(MyKind* self);
void check(mut MyKind* self, ModuleIR* m, mut EmitCtx* ec);
void emit(mut MyKind* self, ModuleIR* m, mut EmitCtx* ec);
```

`info` returns `KindInfo { EmitMode mode; SubsetPolicy policy; string prelude; Define[] defines; }`:

- `mode`: `AlongsideC` (normal C plus the emitter's files), `COnly` (normal C only; the kind just
  enforces its policy) or `ReplaceC` (no C for the module's functions; using one from C-emitted code is
  E0954).
- `policy`, starting from `emit.permissive()`: the flags `allow_pointers`, `allow_pointer_casts`,
  `allow_raw_slices` (`@slice`), `allow_c_import`, `allow_recursion`, `allow_arena`,
  `allow_ctx`, `allow_ctx_writes`, `allow_threads`, `allow_tagged_unions`, `allow_interfaces`,
  `single_threaded_program` (E0955 when the program uses threads anywhere) and `check_reachable` (also
  check every function the module calls in other modules); three flags, off in `permissive()`, carve
  exceptions out of a restriction: `allow_pointer_to_int` (pointer → integer casts despite
  `allow_pointer_casts = false`), `allow_plain_c` (`@c_import` and plain-data C functions and values
  despite `allow_c_import = false`) and `local_arenas_only` (with `allow_arena`, only local `Arena`
  variables and no `ctx.temp`); plus `deny`: fully qualified items
  (`std.mem.arena_allocator.ArenaAllocator`) or module globs (`std.mem.arena_allocator.*`) the module may
  not use. Every expression, statement, type and declaration written in the module's file is checked
  (instances of the module's own generics included); violations are E0952.
- `prelude`: an import added to every module of the kind (`std.gc` gives namespace `gc`, `std.clib.*` a
  glob, `gpu.shader as gpu` an aliased import), unless the module already has it.
- `defines`: build-wide `-D` defines turned on when any module uses the kind; the whole program is
  loaded again with them, so `@if(define("NAME"))` sees them everywhere.

After analysis, the compiler sends every module of the kind that passed its policy to `emit` as a
`ModuleIR` (protocol version 4): active build defines, types, typed expressions and statements (a reference
to another module's immutable global appears as its initializer; a `Func` expression naming a generic instance
lists its type arguments), structs in
by-value dependency order (with field attributes), enums, functions (with body statement indices), and globals (with initializer
expression indices), each with span, doc comment and attribute uses; generic definitions, instances and
tests are left out. The emitter reports back through `EmitCtx`:

- `error` / `warn`: E0953 / W0004 at a span;
- `add_file(rel_path, content)`: written next to the build output (`vex build`) or into
  `target/<profile>/` (`vmm build`);
- `add_c(c_code)`: splices a C snippet into the program's generated C output (e.g. embedded kernel sources
  or startup registration);
- `link_name(c_name, new)`: renames a function, struct, enum or global of the module in the emitted C (an
  unknown name or one already taken is E0953).

Emitters are built once into host programs cached under `$VEX_HOME/cache/emitters/` (a build failure is
E0951). Every compile runs them, `vex check` included; the editor only runs the policy check.

## GPU shader modules (`gpu`)

Opt into the compiler-bundled `gpu` package by adding `vex_packages = ["gpu"]` under `[package]` in
`vmm.toml` (or `--pkg gpu` on the `vex` CLI). This registers `import gpu;`, `import gpu.window;`, and the
`gpu` module kind (`gpu module shaders;`).

Inside a `gpu module`, `gpu.shader` is imported implicitly as `gpu`. Shaders use `std.math` (`Vec2`, `Vec3`,
`Vec4`, `Mat3`, `Mat4`, `Ray`, scalar math) directly and mark entry points with `@gpu.vertex`, `@gpu.fragment`,
`@gpu.compute(local_x: ..., local_y: ..., local_z: ...)`, `@gpu.ray_gen`, `@gpu.miss`, `@gpu.closest_hit`, or
`@gpu.any_hit`. Per-draw/per-dispatch uniform structs are marked `@gpu.push` and validated for C23 vs GPU
std140/std430 alignment at compile time. The pure-Vex emitter compiles every entry point directly to
SPIR-V 1.6 binary (Vulkan 1.3), HLSL (DirectX 12 / 11), MSL (Metal), and GLSL 450 / 330 source (OpenGL 4.5 / 3.3 fallback) with zero external
shader compiler dependencies, embedding them in the binary for `gpu.shader("mod", "entry")`.

### What shaders may use

Shader code is ordinary Vex within the limits of the `gpu` kind:

- **Types:** `bool`, `i32`, `u32`, `usize` and `isize` (32 bits in shaders), `f32`, simple enums, fixed
  arrays, the module's structs, `std.math` `Vec2`/`Vec3`/`Vec4`, `Mat3`/`Mat4` and `Ray`, and the `gpu`
  handles. Other integer widths, `f64`, strings, slices and pointers are errors.
- **Statements and expressions:** all of `if`, `while`, both `for` forms over ranges, `break`, `continue`,
  `match` on integers and enums, `return`, compound assignment, array and struct literals, indexing, and all
  operators. `defer`, `with` and `if` unwrapping are not available.
- **Functions:** other functions and methods of the same module (no recursion, no pointer parameters), the
  `std.math` scalar `f32` functions, vector and matrix methods, and `Ray.at`. Immutable constants, including
  imported ones, may be used.
- **Push structs** hold 32-bit scalars, vectors, `Mat4` and resource handles.
- **Storage buffers:** the element type of `gpu.buffer_load<T>`, `buffer_store` and `buffer_len<T>` is made of
  32-bit fields and has the same layout as on the CPU (a `Vec3` element is 12 bytes).

The SPIR-V (Vulkan) output supports everything above and every `gpu` intrinsic; anything else is a build error
(E0953). The other targets may support less. An entry point that one of them cannot express gets no source for
that target, the build reports a warning (W0004) naming the target, and creating its pipeline there fails:

- **OpenGL:** resource handles must be written as push fields (`gpu.sample(u.albedo, u.smp, uv)`), not kept
  in locals or passed to helper functions. Shaders using ray queries or raytracing stages have no OpenGL
  version, without a warning (`Capabilities` reports the missing feature).
- **Direct3D and Metal:** `match`, array literals, three-clause `for`, `buffer_len`, `sample_cube` and several
  of the other intrinsics are not supported yet. Raytracing pipeline stages have no version there.

Raytracing pipelines (Vulkan) use `@gpu.ray_gen`, `@gpu.miss`, `@gpu.closest_hit` and `@gpu.any_hit` entry
points. A struct marked `@gpu.payload` is the ray payload: ray generation shaders declare a local one and pass
`&mut` it to `gpu.trace_ray<Payload>(..)`, and miss and hit shaders take it as a `mut Payload*` parameter. A
hit shader may also take a `@gpu.hit_attrib` struct (for triangles, a `Vec2` of barycentrics).

Every `gpu module` also writes `<module>.vxshaders` next to the build output: a bundle of all its
entry points (SPIR-V, GLSL, HLSL, MSL and reflection). `import gpu.bundle;` loads one at runtime
(`bundle.load_shader_bundle_file(path)`, then `b.shader("entry")` gives a `ShaderEntry` for the usual
pipeline constructors), which is how an editor hot-reloads shaders: regenerate the bundle with
`vex artifacts shaders.vx --pkg gpu -o dir` (no executable is built), load it, and swap pipelines.

Clip space is the same on every backend: depth range `[0, 1]` (OpenGL is normalized to it) and +Y up in
NDC (`y = +1` is the top of the render target). Build projections with the `[0, 1]` helpers of
`std.math.mat` (`perspective_zo`, `orthographic_zo`, reversed-Z `perspective_reverse_zo` and
`perspective_infinite_reverse_zo`); `mat.perspective` and `mat.orthographic` are OpenGL-style `[-1, 1]`.

```vex ignore
gpu module shaders;

import std.math.vec.*;
import std.math.mat.Mat4;

@gpu.push
pub struct FrameUniforms {
    pub Mat4 mvp;
    pub Vec4 tint;
}

pub struct Vertex {
    @gpu.location(0) pub Vec3 pos;
    @gpu.location(1) pub Vec3 color;
}

pub struct Varyings {
    @gpu.builtin("position") pub Vec4 pos;
    @gpu.location(0) pub Vec3 color;
}

@gpu.vertex
pub Varyings vs_main(Vertex v, FrameUniforms* u) {
    return Varyings { pos: u.mvp.mul_vec4(vec4(v.pos.x, v.pos.y, v.pos.z, 1.0)), color: v.color };
}
```

## Web modules (`web`)

Opt into the compiler-bundled `web` package with `vex_packages = ["web"]` under `[package]` in `vmm.toml`
(or `--pkg web` on the `vex` CLI). It registers `import web;` (and `web.table`, `web.auth`, `web.jobs`, ...) and
the `web` module kind: `web module service;`. A `web module` is a set of request handlers that can run on
any node of a cluster, and the kind enforces what that requires:

- `web` is imported as `web` automatically.
- No threads (`spawn`, `parallel for`, `Mutex`, atomics), no `@c_import`, and no direct I/O
  (`std.fs`, `std.net`, `std.process`, `std.thread`): handlers get their data through `c.tx` and their
  effects through `c.after`, so they can be retried, moved and replayed.
- No mutable globals: all state lives in tables.
- Route paths start with `/`, have at most 8 `:param` segments and no duplicate names; a literal
  `c.param("x")` must name a `:x` segment of the route; a `@web.Table` struct tags exactly one
  `@web.Key` field.

### Routes and middleware

A route is a function `web.Resp name(mut web.Ctx* c)` tagged `@web.Get("/path")`, `@web.Post`,
`@web.Put`, `@web.Delete`, `@web.Page` (server-rendered HTML), `@web.Static`, `@web.Ws` (WebSocket
upgrade) or `@web.Rpc("name")` (typed `std.pack` RPC at `POST /_rpc/<name>`); each accepts
`use: ["mw", ...]`. There is no registration: the router is built from `@collect` at compile time.

```vex ignore
web module service;

@web.Get("/users/:id")
web.Resp user(mut web.Ctx* c) {
    string id = c.param("id") ?? "";          // checked against the route at compile time
    return web.text(id);
}

@web.Middleware("auth", weight: 10)
web.Flow require_login(mut web.Ctx* c) {
    if (!c.principal().authenticated) {
        c.response = web.status(401);
        return web.Flow.Stop;
    }
    return web.Flow.Next;
}
```

`@web.Middleware(name, weight:, global:, after:)` runs in ascending `weight` order before the
handler (descending for `after: true`); `@web.Require(scope:, role:)` guards a route against the
authenticated `Principal`; `@web.OnError` observes 5xx responses.

### Data: tables and transactions

`@web.Table` structs are typed rows. Each request gets an optimistic transaction `c.tx`
(`web.table.Tx`): snapshot reads, read-your-writes, and a commit that validates every key it read.
`web.handle_with_store` commits when the status is below 500 and retries on `TxError.Conflict` up to
`MAX_TX_RETRIES` times. When the store is attached to a Raft node (`web.node`, `web.peer.attach_store`) the
commit is shipped to the leader and validated again on every replica when the log entry applies, so the
outcome is the same everywhere.

### Tiers and attributes

| Attribute / API | Meaning |
|-----------------|---------|
| `c.after("topic", payload)` | enqueue a job inside the request's transaction (transactional outbox) |
| `@web.Queue("topic")` `void f(string payload)` | consumer; delivery is at-least-once |
| `@web.Cron("every 30s")` / `("*/15 * * * *")` `void f()` | runs once per tick across the cluster |
| `@web.Migrate(version: N)` `void f()` | schema step, run once per version cluster-wide before a release is promoted |
| `c.subscribe(TABLE)` | live query: stream committed changes as Server-Sent Events |
| `@web.Ws("/path")` / `@web.Live("topic")` | WebSocket rooms; all sockets of a room live on its owner node |
| `web.entity` | single-owner serialised actors with replicated state |
| `web.eventual` | gossip CRDTs: counters, last-writer-wins registers, global rate limits |
| `web.shard` | multi-Raft key ranges, split/merge, cross-shard two-phase commit |

### Running it

`web.node` assembles a cluster node in one value. The `vexd` daemon (`vex web`, see `vex docs`)
supervises worker processes, proxies traffic, and deploys release binaries with canary splits,
rollback and a Landlock/seccomp sandbox. The guide *Fullstack Web (WishBox)* walks through all of
it.
