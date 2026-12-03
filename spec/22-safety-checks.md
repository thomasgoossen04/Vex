# Safety checks

Besides type checking, the compiler runs a static analyzer before generating code, and the generated
code keeps a few cheap run-time checks. None of this needs annotations.

## Compile time

| Check | Rejects | Codes |
|-------|---------|-------|
| Mutability | assigning immutable bindings or globals, writing through read-only pointers, slices or strings, `&mut` of immutable places, `mut self` calls on immutable receivers | E0384, E0594, E0596 |
| Null safety | dereferencing, field access, indexing or calling through a nullable pointer without unwrapping | E0801 |
| Pointer lifetimes | pointers that outlive the memory they point to (below) | E0515, E0597, E0598, E0591, E0595 |
| Initialization | immutable locals and globals without an initializer, uninitialized non-null pointers | E0381 |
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
| lock | `mutex.lock()` | be stored outside its block, returned, or used after `unlock()` (E0912) |
| scoped job | `spawn` inside `scope` | leave the scope (E0914) |
| global, parameter, call result | `&GLOBAL`, a `T*` parameter | (no restriction) |

```vex compile_fail E0515
int* dangling() {
    int x = 5;
    return &x;          // E0515: `x` dies when the function returns
}
```

- The origin follows the value through locals, struct fields and slicing; `@slice(p, n)` keeps the
  origin of `p`.
- A `defer` that resets an arena or unlocks a mutex affects only the code after the block, not the
  statements that follow the `defer` line.
- A loop body is checked as if it runs twice: a pointer used at the top of the body is stale when the
  end of the previous iteration reset its arena, mutated its owner or unlocked its mutex.
- The owner of a `@borrow` / `@view` result is the local at the root of the receiver (`self` in
  `self.items.items()`); any mutating call on, or assignment through, that local invalidates it.
- Known limitations: a function may store a pointer parameter into memory reachable from another
  parameter, and a function that returns its pointer argument hands back a pointer with no
  restriction (so a `@view` passed through it escapes); both need lifetime annotations and are not
  caught. Freeing heap memory (`mem.destroy`, `free_slice`) is not tracked either.

## Run time

- Array, slice and string indexing and slicing are bounds-checked in every build; a failed check panics
  with the source location.
- `assert` and `assert_eq` stay active in release builds; `debug_assert` runs in debug and test builds
  ([Testing](spec:testing/assertions)).
- `Mutex.unlock()` panics when the mutex is not held; `std.collections.pool` handles detect stale access.
