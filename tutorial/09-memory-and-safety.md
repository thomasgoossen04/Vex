# Memory management and safety checks

Vex has no garbage collector (unless you opt into a [`gc module`](tutorial:module-kinds)) and no
hidden destructors. Instead, you choose how memory is allocated — stack, arenas, allocators, or
generational pools — while the compiler tracks pointer origins to stop dangling pointers at
compile time.

## Stack allocation and escape analysis

Prefer returning structs by value. Returning a pointer to a local variable is rejected at compile
time (`E0515`):

```vex compile_fail E0515
int* dangling() {
    int x = 42;
    return &x;      // E0515: pointer to local `x` cannot escape
}
```

Storing a pointer to a local variable into a global, an outer-scope variable, or behind a pointer
parameter is likewise rejected (`E0597`).

## Built-in `Arena`

An `Arena` allocates linearly from a block of memory and frees everything at once with `reset()`
or `destroy()`. Pair every `Arena.create` with `defer a.destroy();`.

```vex
module main;

import std.fmt;

struct Node { int value; }

// Take `mut Arena*` as a parameter when returning arena-allocated pointers.
mut Node* make_node(mut Arena* a, int v) {
    mut Node* n = a.alloc<Node>();
    n.value = v;
    return n;
}

int main() {
    mut Arena scratch = Arena.create(4096);
    defer scratch.destroy();

    mut Node* n = make_node(&mut scratch, 42);
    mut int[] nums = scratch.alloc_slice<int>(4);
    for (i in 0..4) {
        nums[i] = (i as int + 1) * 10;
    }

    fmt.println("node = {}, nums[3] = {}", [fmt.i(n.value as i64), fmt.i(nums[3] as i64)]);

    // Resetting reclaims all allocations for the next frame/iteration.
    scratch.reset();
    return 0;
}
```

The compiler enforces arena lifetimes statically:

- Returning or storing a pointer allocated from a *local* arena is rejected (`E0598`).
- Using a pointer or slice after `arena.reset()` or `arena.destroy()` is rejected (`E0591`):

```vex compile_fail E0591
void bad() {
    mut Arena a = Arena.create(256);
    mut int* p = a.alloc<int>();
    a.reset();
    *p = 1;         // E0591: `p` invalidated by `a.reset()`
}
```

## Allocators (`std.mem`) and `ctx.allocator`

Standard collections and `std.mem` functions accept a `mut Allocator` interface. The implicit
context provides `ctx.allocator` (backed by the default `HeapAllocator`):

```vex
module main;

import std.collections.list;
import std.mem;

int main() {
    // Allocate and free a slice explicitly:
    mut int[] buf = mem.alloc_slice<int>(ctx.allocator, 4).expect("oom");
    defer mem.free_slice(ctx.allocator, buf);
    buf[0] = 7;

    // Or use a standard collection:
    mut list.List<int> xs = list.create<int>(ctx.allocator);
    defer xs.destroy();
    _ = xs.push(10);
    _ = xs.push(20);
    assert_eq(xs.len, 2);
    return 0;
}
```

`std.mem` also ships `FixedBufferAllocator` (no heap allocations at all) and `ArenaAllocator`
(adapts an arena to the `Allocator` interface).

## Generational pools (`Pool<T>`) and `@borrow`

When entities are created and destroyed in arbitrary order, use `std.collections.pool.Pool<T>`.
It hands out lightweight `Handle<T>` values that detect stale access if a slot is reused.

```vex
module main;

import std.collections.pool;

struct Enemy { int hp; }

int main() {
    mut pool.Pool<Enemy> enemies = pool.with_capacity<Enemy>(ctx.allocator, 8).unwrap();
    defer enemies.destroy();

    pool.Handle<Enemy> h = enemies.spawn(Enemy { hp: 30 }).unwrap();

    // `get_mut` is marked `@borrow`: the returned pointer cannot outlive the call's scope
    // or be used after another mutating operation on `enemies`.
    if (mut Enemy* e = enemies.get_mut(h)) {
        e.hp -= 10;
    }

    bool removed = enemies.despawn(h);
    assert(removed, "despawn succeeds once");
    assert(!enemies.is_alive(h), "stale handle is detected");
    return 0;
}
```

## Low-level memory primitives

For writing custom allocators or binary parsers, Vex provides:

- `@sizeof(T)` and `@alignof(T)` (return `usize`, work on generic type parameters too).
- `@slice(ptr, len)` to build a `T[]` / `mut T[]` from a typed non-null pointer and length (preserving the pointer's origin).
- Pointer casts (`p as mut u8*`, `p as usize` for alignment math). Integer-to-pointer casts are not allowed (`E0605`).

## Summary of safety checks

| Checked at compile time | Checked at run time |
|-------------------------|---------------------|
| Mutability (`E0384`, `E0594`, `E0596`) | Array, slice, and string bounds |
| Null pointer unwrapping (`E0801`) | `assert` / `assert_eq` (and `debug_assert` in debug) |
| Stack, arena, `@borrow`, and lock lifetimes (`E0515`, `E0591`, `E0595`, `E0597`, `E0598`, `E0912`) | `Mutex.unlock()` ownership |
| Exhaustive `match` (`E0810`) & constant bounds (`E0820`) | Stale `Pool` handles |
| Data races in `parallel for` / `scope` (`E0902`–`E0904`, `E0911`) | |

See [Memory](spec:memory) and [Safety checks](spec:safety-checks).
