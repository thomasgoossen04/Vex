# Memory bugs the compiler catches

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

Because this is inferred from the body, editing a `pub` function can break callers in other packages. If
you publish a library, pin the promise: `@noescape("p")` makes it an error (E0590) for the body to ever
store `p`, and `@escapes("p")` makes callers treat `p` as stored even before the body does.

```vex compile_fail E0590
int? mut LAST = null;

@noescape("p")
pub int peek(int* p) {
    LAST = p;           // E0590: `peek` promised not to keep `p`
    return *p;
}
```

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

These are not compile errors. In C they would be undefined behaviour; in Vex they are fully defined, so
the optimizer can never delete a bounds check because of them:

- integer overflow wraps (`I32_MAX + 1 == I32_MIN`); use `math.checked_add` and friends to detect it;
- division or remainder by zero, and `MIN / -1`, panic;
- shift counts are taken modulo the shift width (`u32 << 33` shifts by 1);
- float → integer casts saturate (`1e30 as int == I32_MAX`, NaN becomes `0`).

```vex
import std.core.*;

# void demo() {
mut int big = I32_MAX;
big += 1;
assert_eq(big, I32_MIN);
# }
```

## Reinterpreting bytes without raw casts

Reading a file format or uploading vertices tempts you to write `@slice(p as u8*, n)` or `p as mut T*`,
and then nothing checks the length. `std.mem` has checked versions for `plain` data (numbers, and arrays
and structs of them):

```vex
import std.mem;

struct Vertex { f32 x; f32 y; }

# void demo(u8[] file) {
Vertex[2] vs = [Vertex { x: 1, y: 2 }, Vertex { x: 3, y: 4 }];
u8[] upload = mem.cast_slice<Vertex, u8>(vs);         // 16 bytes, same memory
u32[] words = mem.cast_slice<u8, u32>(file[0..8]);    // panics on a bad length or alignment
mut u32 flags = 0;
mut u8[] raw = mem.bytes_of_mut(&mut flags);
raw[0] = 1;
# }
```

## Making the rules strict: `safe` modules

The checks above apply everywhere, but ordinary code may still use `@slice`, pointer casts, any C
function, and arenas the compiler cannot follow. Writing `safe` before `module` turns those off for that
file (E0952), while keeping manual memory management, pointers and threads:

```vex
safe module parser;

import std.mem;

u32 magic(u8[] file) {
    u32[] words = mem.cast_slice<u8, u32>(file[0..4]);
    return words[0];
}

int main() {
    mut Arena a = Arena.create(4096);   // arenas only as locals, used through their own methods
    defer a.destroy();
    mut u8[] buf = a.alloc_slice<u8>(4);
    buf[0] = 1;
    assert_eq(magic(buf), 1);           // little-endian
    return 0;
}
```

A `safe` module rejects `@slice`, pointer → pointer casts, C functions whose arguments or result are not
plain data (`math.h`'s `sqrt` is fine, `strlen` is not), `Arena` fields, parameters and `&arena`,
`ctx.temp`, assigning `ctx` fields, and raw `std.thread` threads (use `scope` / `spawn`). Calls into
ordinary modules are trusted, so put the unsafe parts there, behind a small safe API. See
[`safe` modules](spec:module-kinds/safe-modules).

## Catching heap bugs at run time

Frees through struct fields or across functions are beyond the compiler. Run your tests on the checked heap
to find them:

```sh
vmm test -D VEX_CHECKED_HEAP
```

Every `ctx.allocator` and std collection then uses a debugging heap: a double free, freeing memory it did
not hand out, or freeing with the wrong size panics with the location, and freed memory is filled with
`0xDE` and never reused, so a stale pointer reads garbage (and a stale pointer *loaded* from freed memory
crashes when followed) instead of silently reading someone else's data. It never returns memory, so use it
for debug and test runs only.

## What is still on you

The compiler trusts C code, functions called from C, and ordinary modules that use `@slice` or pointer
casts (`p as mut T*`). A use-after-free through a struct field or a copy stored elsewhere is only caught at
run time by the checked heap, and only if a test reaches it. Keep the unsafe parts small, wrap them in
`safe` modules' APIs, and test them on the checked heap. For long-lived object graphs, prefer `Pool<T>`
handles or a `gc module`.
