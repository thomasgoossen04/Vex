# Module kinds (`clib`, `gc`, `compute`, and custom kinds)

A keyword placed before `module` selects a **module kind** (`<kind> module name;`). A module kind
can enforce a language subset policy and emit extra output files alongside (or instead of) C.
Vex ships with three built-in kinds — `clib`, `gc`, and `compute` — and lets projects define custom kinds.

## Exporting a C library: `clib module`

A `clib` module compiles like normal Vex **and** generates a C header (`<module>.h`) for its `pub`
items, complete with `extern "C"` guards and doc comments:

```vex ignore
/// Geometry routines exported to C.
clib module geom;

pub struct Point { pub f64 x; pub f64 y; }          // all fields pub -> transparent C struct
pub struct Polygon { Point[64] points; usize len; } // private fields -> opaque `geom_Polygon*`
pub enum Metric { Euclidean, Manhattan }

pub f64 distance(Point a, Point b, Metric m) {
    return 0.0;
}

// `@c_name` (from the implicit `std.clib` prelude) overrides the exported C symbol name:
@c_name("geom_polygon_area")
pub f64 area(Polygon* self) {
    return 0.0;
}
```

Exported `pub` signatures must be C-compatible (`E0953`): primitives, `string`, simple `pub` enums,
transparent structs of the module, and pointers (including opaque struct handles). Slices, tagged
unions, interfaces, and function pointers are rejected in `pub` signatures of a `clib` module.

Building a `vmm` library package containing a `clib` module produces both `lib<name>.a` and the
generated `.h` header in `target/<profile>/`.

## Garbage-collected modules: `gc module`

When you want automatic memory management without manual frees, mark a module `gc module`:

```vex ignore
gc module app;

struct Node {
    int value;
    Node? next;
}

Node? push(Node? head, int v) {
    // `gc` (`std.gc`) is imported implicitly; allocations are reclaimed automatically.
    return gc.new(Node { value: v, next: head });
}

int main() {
    Node? mut head = null;
    for (i in 0..5) {
        head = push(head, i);
    }
    return 0;
}
```

In a program with a `gc module`:

- `gc.new<T>(val)` and `gc.new_slice<T>(n)` allocate on the conservative mark-and-sweep GC heap.
- Every `HeapAllocator` allocation in the program (including `ctx.allocator` and standard
  collections) is automatically GC-backed.
- To keep GC pointers safe, the `gc` subset policy forbids (`E0952`) raw C interop, pointer casts,
  `@slice`, `Arena`/`ctx.temp`, `context` writes, and threads (`E0955`). Stack-escape checks still
  apply, and `gc` modules can freely call trusted functions in normal modules.

## GPU compute modules: `compute module`

A `compute module` compiles `@compute.kernel` functions written in Vex to **OpenCL C** (`.cl`) or
**CUDA C** (`.cu`), embeds the generated kernel source in the executable, and lets CPU code dispatch
it through `std.compute`. The next lesson — [GPU compute](tutorial:gpu-compute) — walks through a
complete OpenCL/CUDA fractal renderer built with `compute module`.

## Custom module kinds

Projects can define their own module kinds as ordinary Vex programs built on `std.emit` (for
example, a shader subset or a binding generator). Implement `emit.ModuleEmitter` (`info`, `check`,
`emit`), call `emit.run(&mut k)` from `main`, and map the kind in `vmm.toml`:

```toml
[module_kinds]
shader = { path = "../shader-kind" }
```

See [Module kinds](spec:module-kinds).
