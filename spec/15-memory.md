# Memory

Vex has no garbage collector by default (see [gc modules](spec:module-kinds/gc-modules) for the
opt-in one). Memory is stack values, globals, and memory from allocators, arenas and pools. The analyzer
checks that pointers do not outlive the memory they point to
([Safety checks](spec:safety-checks/pointer-lifetimes)).

## Allocators

Heap memory goes through the `std.mem.Allocator` interface. Everything that allocates takes the
allocator to use; `ctx.allocator` is the current one (a `HeapAllocator` by default) and can be replaced
for a scope ([the context](spec:concurrency/the-context)).

```vex
import std.mem;
import std.collections.list;
import std.collections.list.List;

# void demo() {
mut List<int> xs = list.create<int>(ctx.allocator);
defer xs.destroy();
_ = xs.push(1);

mut int* one = mem.create<int>(ctx.allocator).expect("out of memory");
*one = 5;
defer mem.destroy(ctx.allocator, one);
# }
```

`std.mem` also has `ArenaAllocator` and `FixedBufferAllocator`; see the std documentation. To look at
memory as bytes without `@slice` and pointer casts, use `mem.bytes_of(&x)` / `mem.bytes_of_mut(&mut x)`
and `mem.cast_slice<T, U>(xs)` / `cast_slice_mut`, which reinterpret [`plain`](spec:generics/the-plain-bound)
data and check length and alignment.

Views into a collection's buffer (`items()`, `items_mut()`, `entries()`, `keys()`,
`StringBuilder.view()`) are [`@view`](spec:attributes/built-in-attributes): they may be kept in a local
but not used after the collection is mutated or destroyed (E0595). To keep the elements, move them out
with `list.take_items()` (an owned `mut T[]`, freed with `mem.free_slice`) or `builder.finish()`.

## Arenas

The built-in `Arena` is a bump allocator over one block: allocation is a pointer increment, and
everything is freed at once.

```vex
struct Particle { f32 x; f32 y; }

# void demo() {
mut Arena arena = Arena.create(64 * 1024);
defer arena.destroy();

mut Particle* p = arena.alloc<Particle>();
mut f32[] samples = arena.alloc_slice<f32>(256);
arena.reset();                     // frees everything; `p` and `samples` may not be used after this
# }
```

- `Arena.create(size)`, `arena.alloc<T>()` (zeroed `mut T*`), `arena.alloc_slice<T>(n)` (zeroed
  `mut T[]`), `arena.reset()`, `arena.destroy()`. Running out of space panics.
- Memory from a local arena may not be returned or stored in a longer-lived place (E0598) and may not be
  used after `reset()` / `destroy()` (E0591).
- `ctx.temp` is a per-thread scratch arena ([Concurrency](spec:concurrency/the-context)).

## Pools and handles

`std.collections.pool` provides `Pool<T>` and `Handle<T>`: a generational object pool backed by an
`Allocator`. Each `Handle<T>` is an index plus a generation, so a handle to a removed value is
detected instead of silently reading reused memory.

```vex
import std.collections.pool;
import std.collections.pool.Pool;
import std.collections.pool.Handle;

struct Enemy { int hp; }

# void demo() {
mut Pool<Enemy> enemies = pool.with_capacity<Enemy>(ctx.allocator, 64).unwrap();
defer enemies.destroy();
Handle<Enemy> h = enemies.spawn(Enemy { hp: 3 }).unwrap();
if (mut Enemy* e = enemies.get_mut(h)) { e.hp -= 1; }
_ = enemies.despawn(h);
bool gone = enemies.get(h) == null;               // true: the handle is stale
# }
```

- `pool.create<T>(alloc)` / `pool.with_capacity<T>(alloc, cap)` create a pool; `pool.destroy()` frees it.
- `pool.spawn(value)` returns `Result<Handle<T>, AllocError>`; `pool.despawn(h)` invalidates `h` and
  returns whether it was still alive.
- `pool.get(h)` / `pool.get_mut(h)` are annotated with `@borrow` and return `T?` / `mut T?` (`null` for
  a despawned or reused slot). The borrowed pointer may not be stored, returned, or kept across any
  mutating call on the pool (E0595).
- `Handle<T>` is a plain value struct (`{ u32 index; u32 generation; }`) that can be stored anywhere and
  compared with `==` / `!=`.

## Type layout

`@sizeof(T)` and `@alignof(T)` are the size and alignment of `T` in bytes, as `usize`. They work on any
sized type, including a type parameter in a generic body, and are allowed in global initializers. The C
compiler computes them, so they cannot be used as array lengths or in `static_assert`. `void` has no
size (E0844).

```vex
mut T[] alloc_raw<T>(mut Arena* a, usize n) {
    mut u8[] bytes = a.alloc_slice<u8>(n * @sizeof(T));
    return @slice(bytes.ptr as mut T*, n);
}
```
