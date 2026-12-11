# Safety checks

Besides type checking, the compiler runs a static analyzer before generating code, and the generated
code keeps a few cheap run-time checks. None of this needs annotations.

## Compile time

| Check | Rejects | Codes |
|-------|---------|-------|
| Mutability | assigning immutable bindings or globals, writing through read-only pointers, slices or strings, `&mut` of immutable places, `mut self` calls on immutable receivers | E0384, E0594, E0596 |
| Null safety | dereferencing, field access, indexing or calling through a nullable pointer without unwrapping | E0801 |
| Pointer lifetimes | pointers that outlive the memory they point to (below) | E0515, E0597, E0598, E0591, E0595, E0590 |
| Freed memory | using or freeing a local again after `mem.destroy` / `free_slice` in the same block | E0589 |
| Initialization | immutable locals and globals without an initializer; `mut` locals, `mut` globals and omitted struct-literal fields whose zero value would be a null non-null pointer, interface or function pointer | E0381 |
| Control flow | non-`void` functions that can end without `return`; unreachable statements | E0318, W0001 |
| Match | non-exhaustive or unreachable arms; `break` inside `match` | E0810, E0811, W0005 |
| Data races | writes to shared state in `parallel for`, overlapping spawns, uses while a spawn runs, detached spawns that borrow, escaping lock pointers | E0902–E0904, E0911, E0912 |
| Constant indexes | constant array indexes or slice bounds out of range | E0820 |
| Ignored results | discarding the value of a non-`void` call without `_ =` | W0002 |

## Pointer lifetimes

Every pointer, slice, string and interface value carries an **origin**: where the memory lives.

| Origin | Example | May not |
|--------|---------|---------|
| stack | `&local`, a slice of a local array | be returned (E0515) or stored where it outlives the local: a global, data behind a parameter, a variable of an outer block, a context field (E0597) |
| local arena | `arena.alloc<T>()` | be returned or stored beyond the arena's block (E0598), or used after `arena.reset()` / `destroy()` (E0591) |
| `@borrow` | `pool.get(h)` | be stored, returned, or used after mutating the owner (E0595) |
| `@view` | `list.items()` | be returned or stored outside a local of the owner's block, or used after mutating the owner (E0595) |
| `match` payload | `x` in `match (&mut u) { V { x } => .. }` | be used after `u` is assigned, borrowed `&mut` or passed to a mutating call (E0595) |
| lock | `mutex.lock()` | be stored outside its block, returned, or used after `unlock()` (E0912) |
| scoped job | `spawn` inside `scope` | leave the scope (E0914) |
| global, parameter, call result | `&GLOBAL`, a `T*` parameter | (no restriction inside the function; callers are checked, see [Calls](spec:safety-checks/calls)) |

```vex compile_fail E0515
int* dangling() {
    int x = 5;
    return &x;          // E0515: `x` dies when the function returns
}
```

- The origin follows the value through locals, struct fields and slicing; `@slice(p, n)` keeps the
  origin of `p`. Only values whose type can hold a pointer have one (`xs.len` of a borrowed `xs` is a
  plain number).
- After an `if`/`else`, a `match` or a loop, a local may hold what any path left in it: a pointer
  assigned in only one branch keeps that branch's origin afterwards (a branch that ends in `return`,
  `break`, `continue` or `panic` does not count; a `break` counts for the code after the loop).
- A `defer` that resets an arena or unlocks a mutex affects only the code after the block, not the
  statements that follow the `defer` line.
- A loop body is checked as if it runs twice: a pointer used at the top of the body is stale when the
  end of the previous iteration reset its arena, mutated its owner or unlocked its mutex.
- A by-pointer `match` binding points into the payload of the matched place. Assigning another value
  to that place (or a place containing it), taking `&mut` of it, or passing it to a mutating call may
  change the variant and reuse the payload's memory for other fields, so later uses of the binding (or
  of a local copied from it) are E0595. Writes through the binding itself and to sibling fields are fine.

```vex compile_fail E0595
enum Shape { Circle { f32 r }, Rect { f32 w, f32 h } }

void demo(mut Shape* s) {
    match (s) {
        Shape.Circle { r } => {
            *s = Shape.Rect { w: 1, h: 2 };
            *r = 2.0;   // E0595: `r` now points into `Rect`'s fields
        },
        else => {},
    }
}
```

- The owner of a `@borrow` / `@view` result is the local at the root of the receiver (`self` in
  `self.items.items()`); any mutating call on, or assignment through, that local invalidates it.
- A `@borrow` / `@view` function may return a borrow of its own first parameter (such as
  `return ok(out.view());` in a `@view` function taking `mut StringBuilder* out`).
- Freeing heap memory is tracked only in straight-line code: after `mem.destroy(a, p)`,
  `mem.free_slice(a, s)` or another `@consumes` function, using the local (or a copy of it) later in
  the same block is E0589, and so is freeing it twice. A free inside a branch or loop leaves the local
  untracked afterwards, and pointers stored in fields or elsewhere are not tracked.

```vex compile_fail E0589
import std.mem;

struct Node { int value; }

void demo() {
    mut Node* n = mem.create<Node>(ctx.allocator).unwrap();
    mem.destroy(ctx.allocator, n);
    n.value = 1;        // E0589: `n` was freed
}
```

### Calls

The compiler infers, for every function, what it does with each parameter that can hold a pointer,
and checks every call against that summary, so no annotations are needed:

| The function... | Then the argument... |
|-----------------|----------------------|
| stores the parameter somewhere long-lived: a global, `ctx`, the heap, a detached `spawn`, or a parameter of a callee that does | may not have a stack, local-arena, `@borrow` / `@view`, lock or scoped-job origin (E0597, E0598, E0595, E0912, E0914) |
| stores it into memory behind another parameter (`*out = p`, `list.push(p)`) | must live at least as long as what that other argument points to (same errors) |
| returns it (or part of it) | — and the call's result gets the argument's origin, so returning `id(&x)` is E0515 |

The diagnostic shows the chain from the call to the store. Calls through interfaces use the summaries of
all implementations, calls through function pointers those of all functions whose address is taken with
that signature; C and C++ functions are trusted. Memory a function allocates itself (`mem.create`,
`mem.alloc_slice`, `gc.new`, ...) belongs to the local that holds it until it is stored elsewhere, so
building and returning a heap object that refers to a parameter is "returns", not "stores somewhere
long-lived". `vex docs` and editor hovers show each function's summary.

```vex compile_fail E0597
int? mut LAST = null;

void remember(int* p) {
    LAST = p;            // `p` is stored in a global
}

void demo() {
    int x = 1;
    remember(&x);        // E0597: `x` dies at the end of `demo`, `remember` keeps it
}
```

- Summaries go one level deep: storing a pointer read through a parameter (`G = h.p`) is not tracked
  as storing the parameter.
- A summary changes when the function body changes, which can turn a call in another package into an
  error. `@noescape` and `@escapes` ([Attributes](spec:attributes/built-in-attributes)) pin it:

```vex compile_fail E0590
int? mut LAST = null;

@noescape("p")
pub int peek(int* p) {
    LAST = p;           // E0590: `p` is declared `@noescape`
    return *p;
}
```

## What the checks do not cover

Inside ordinary modules, `@slice`, pointer casts and C calls are trusted, heap memory freed through a
pointer stored in a field or passed across calls is not tracked, and arenas outside a local variable
(`ctx.temp`, an `Arena*` parameter) can be reset behind a pointer's back. A
[`safe` module](spec:module-kinds/safe-modules) rejects all of these except the heap case; a
[`gc` module](spec:module-kinds/gc-modules) closes that too, at the cost of a garbage-collected heap
and no threads.

## Run time

- Array, slice and string indexing and slicing are bounds-checked in every build; a failed check panics
  with the source location.
- Integer division and remainder by zero, and `MIN / -1`, panic in every build. Integer overflow wraps
  and shift counts are taken modulo the shift width ([Expressions](spec:expressions)), and float → integer
  casts saturate ([Casts](spec:types/casts)), so arithmetic has no undefined results the optimizer could exploit.
- `assert` and `assert_eq` stay active in release builds; `debug_assert` runs in debug and test builds
  ([Testing](spec:testing/assertions)).
- `Mutex.unlock()` panics when the mutex is not held; `std.collections.pool` handles detect stale access.
- Building with `-D VEX_CHECKED_HEAP` turns the default heap (`HeapAllocator`, so `ctx.allocator` and
  the std collections) into a checking heap for debug and test runs: freeing a block twice, freeing
  memory it did not hand out or freeing with the wrong size panics, and freed memory is filled with
  `0xDE` and never reused, so a stale pointer reads poison instead of another object's data. New
  blocks are filled with `0xCD`. Memory is never returned to the system, so leave it off in release
  builds and on memory-constrained targets.
