# Memory bugs the compiler catches

<!-- DRAFT: written 2026-12-10 with the memory-safety work (layers 0–2 + `@consumes`); review before release. -->

Vex has no garbage collector and no borrow checker, but the compiler still rejects the common ways C
programs corrupt memory. This lesson walks through each mistake, the error you get, and the usual fix.
The full rules are in [Safety checks](spec:safety-checks).

## Returning a pointer to a local (E0515)

A local dies when its function returns, so a pointer to it must not leave the function.

```vex compile_fail E0515
int* make() {
    int x = 5;
    return &x;          // E0515: `x` dies when the function returns
}
```

**Fix:** return the value itself, or write into memory the caller owns.

```vex
void make(mut int* out) {
    *out = 5;
}
```

## Storing a pointer where it outlives its target (E0597)

The same goes for storing `&local` in a global, a `ctx` field or a variable of an outer block, even when
another function does the storing: the compiler knows what every function does with its pointer
parameters, and the error shows the chain (`passed to `remember``, then `stored into `LAST``).

```vex compile_fail E0597
int? mut LAST = null;

void remember(int* p) {
    LAST = p;
}

void demo() {
    int x = 1;
    remember(&x);       // E0597: `remember` keeps `&x`, but `x` dies at the end of `demo`
}
```

**Fix:** keep data that must outlive the call in a global, on the heap, or in an arena owned by the caller,
or change the callee to copy the value. Editor hovers and `vex docs` list what a function does with its
parameters ("`p` escapes (stored into `LAST`)").

## Using arena memory after a reset (E0591, E0598)

Everything allocated from an `Arena` dies on `reset()` / `destroy()`, and a local arena dies with its
block.

```vex compile_fail E0591
# void demo() {
mut Arena a = Arena.create(256);
defer a.destroy();
mut int* n = a.alloc<int>();
a.reset();
*n = 1;                 // E0591: the reset freed `n`
# }
```

**Fix:** allocate again after the reset, or reset only once the data is no longer needed. To return arena
data, take `mut Arena*` as a parameter so the caller's arena owns it (otherwise E0598).

## Keeping a view across a mutation (E0595)

`list.items()` and other `@view` results point into the collection's buffer, which moves when it grows.

```vex compile_fail E0595
import std.collections.list;
import std.collections.list.List;

# void demo() {
mut List<int> xs = list.create<int>(ctx.allocator);
defer xs.destroy();
_ = xs.push(1);
int[] v = xs.items();
_ = xs.push(2);         // may reallocate
int first = v[0];       // E0595: `v` is stale
# }
```

**Fix:** fetch the view again after the mutation (`v = xs.items();`), and never return a view or store it
in a field (wrapping it, as in `return ok(xs.items());`, does not help). To hand the elements to the
caller, move them out with `xs.take_items()`.

## Changing a tagged union while matching on it (E0595)

A `match (&mut u)` binding points into the current variant's fields. Assigning another variant reuses that
memory for different fields.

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

**Fix:** finish with the binding before changing the value, or `match` again afterwards.

## Using heap memory after freeing it (E0589)

`mem.destroy` and `mem.free_slice` free their argument; using the local again (or freeing it twice) in the
same block is an error.

```vex compile_fail E0589
import std.mem;

struct Node { int value; }

# void demo() {
mut Node* n = mem.create<Node>(ctx.allocator).unwrap();
mem.destroy(ctx.allocator, n);
n.value = 1;            // E0589: `n` was freed
# }
```

**Fix:** free after the last use; `defer` does that for you.

```vex
import std.mem;

struct Node { int value; }

# void demo() {
mut Node* n = mem.create<Node>(ctx.allocator).unwrap();
defer mem.destroy(ctx.allocator, n);
n.value = 1;
# }
```

This check only covers straight-line code: a free inside an `if` or a loop, and pointers kept in struct
fields, are not tracked. For long-lived graphs of objects, prefer `Pool<T>` handles (stale handles are
detected at run time) or a `gc module`.

## A null pointer hiding in a zeroed value (E0381)

`mut` locals, `mut` globals and fields left out of a literal start zeroed. That is fine for numbers, but a
non-null pointer, interface or function pointer would be null, also when it sits inside a struct (a
`List` holds a `mut Allocator`).

```vex compile_fail E0381
struct Holder { int* p; int n; }

# void demo() {
mut Holder h;           // E0381: `h.p` would be null
# }
```

**Fix:** initialize it (`Holder { p: &x, n: 0 }`), build it with its constructor (`list.create<int>(..)`),
or make the field nullable (`int? p`) or an `Option<T>` when "not set yet" is a real state.

## Integer surprises are defined, not undefined

These are not compile errors, but they used to be C undefined behaviour and are now fully defined, so
the optimizer can never delete a bounds check because of them:

- integer overflow wraps (`I32_MAX + 1 == I32_MIN`); use `math.checked_add` and friends to detect it;
- division or remainder by zero, and `MIN / -1`, panic;
- shift counts are taken modulo the shift width (`u32 << 33` shifts by 1).

```vex
import std.core.*;

# void demo() {
mut int big = I32_MAX;
big += 1;
assert_eq(big, I32_MIN);
# }
```

## What is still on you

The compiler trusts C code, functions called from C, and memory you reach through raw casts (`@slice`,
`p as mut T*`). A use-after-free through a struct field or a copy stored elsewhere is not caught either.
Keep those parts small and well tested.
