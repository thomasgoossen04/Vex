# Context and concurrency

Vex has structured fork-join parallelism on one implicit pool of worker threads, plus a per-thread
**context** for ambient state such as the current allocator or logger. There is no async/await and
there are no green threads.

**Sequential semantics are always valid**: a program must behave the same when every job runs inline
on the calling thread (`VEX_WORKERS=0`), except for the order in which iterations run.

## The context

```vex
enum Level { Debug, Info, Warn }

pub context {                     // without `pub`: fields private to this module
    Level level = Level.Info;     // initializer: a constant expression
    int depth;
}

void nested() {
    with ctx.depth += 1;          // save, increment, and restore on every exit
    if (ctx.level == Level.Debug) { }
}
```

- A module declares context fields in `[pub] context { Type name [= init]; ... }` blocks. All fields of
  all loaded modules form one structure that exists once per thread.
- `ctx.name` reads or assigns a field from any function. The name must be unique among the fields
  visible from the current module (E0909); `ctx.module.name` qualifies it with an imported module (or
  the current module's last path segment). Unknown or private fields are E0901. `ctx` is a contextual
  name: a local or item called `ctx` hides the context.
- Assignment is permanent, like a thread-local global. Initializers are constant expressions (which
  here includes `&some_global`); non-null pointer, interface and function pointer fields need one. The
  name `temp` is reserved, and a module may not declare a field twice (E0900). Fields cannot be
  `atomic<T>` or `Mutex<T>` (E0908).
- A context field outlives every block, so storing a pointer to a local (or to a local arena's memory)
  in it is E0597 / E0598, **unless the same block restores the field with `with ctx.f = ...;`** (or
  `defer ctx.f = ...;`).
- Every job (`parallel for` chunk, `spawn`) starts with a copy of the context of the code that started
  it; assignments inside a job stay in that job.
- `ctx.temp` (`mut Arena*`) is a built-in per-thread scratch arena of 4 MiB, created on first use. It may
  be reassigned and is reset by the user (`ctx.temp.reset()`). Inside a `parallel for` chunk it is that
  worker's own arena, freed when the chunk ends; such memory may not leave the loop body (E0598).
- The standard library declares fields such as `ctx.allocator` (`std.mem`) and `ctx.level`,
  `ctx.log_sink`, `ctx.tag` (`std.log`).

## `parallel for`

```vex
struct Particle { f32 pos; f32 vel; f32 mass; }

void step(mut Particle[] particles, f32 dt) {
    parallel for (i, mut p* in particles) { p.pos += p.vel * dt; }
}

f32 total_mass(Particle[] ps) {
    mut f32 total = 0;
    mut f32 heaviest = 0;
    parallel for (p in ps) reduce(+: total, max: heaviest) {
        total += p.mass;
        if (p.mass > heaviest) { heaviest = p.mass; }
    }
    return total;
}
```

- The iteration forms of `for` over ranges, arrays, slices and strings; a C-style loop is E0913.
- **Body rules (E0902)**: inside the body, writing to state declared outside it is rejected, except
  1. through the element binding (`mut p*`),
  2. `out[i]` / `&mut out[i]` (and places inside it) where the index is exactly the loop's index or range
     variable,
  3. `reduce` variables,
  4. `ctx` fields,
  5. atomic and mutex methods.

  Writes are assignments, `&mut`, mutable slicing or iteration, and calls of `mut self` methods
  (`ctx.temp` is allowed). Writing a global is E0902. Calls into other functions are not checked.
- `break` and `return` in the body are E0906; `continue` is allowed; `defer` runs per iteration.
- **`reduce(op: var, ...)`**: `op` is `+ * min max` (numbers), `& | ^` (integers) or `&& ||` (`bool`);
  `var` is a `mut` local declared before the loop (E0910 otherwise). Each chunk works on a private copy
  that starts at the identity (`+`, `^`: 0, `*`: 1) or, for idempotent operators, at the variable's
  current value; afterwards the partials are combined into the variable **in chunk order**, so results
  are deterministic for a given worker count.
- The iterations are split into at most `min(n, 4 × threads, 256)` chunks.

## `scope` and `spawn`

```vex
int sum(int[] xs) {
    mut int s = 0;
    for (x in xs) { s += x; }
    return s;
}

int parallel_sum(int[] data) {
    mut int total = 0;
    usize mid = data.len / 2;
    scope {
        var left = spawn sum(data[0..mid]);
        total = left.wait() + sum(data[mid..data.len]);
    }                                   // every job of this scope has finished here
    return total;
}
```

- `spawn call` evaluates the arguments, starts the call as a job and yields a `Job<T>`, where `T` is the
  call's return type (`Job` alone is `Job<void>`). The call must be a direct call of a function or
  method; builtins, interface methods, function pointers and variadic C functions are E0905.
- `job.wait()` blocks until the job is done (the waiting thread runs it itself if no worker has started
  it) and returns the result; `job.done()` polls.
- **Scoped spawns** (lexically inside `scope { }`, not crossing a `parallel for` body) join at the end
  of the scope on every exit path, before the block's `defer`s, and their arguments may borrow locals:
  - the `Job` may not outlive the scope (E0914);
  - two spawns in one scope whose borrowed places overlap with at least one `&mut` are E0903 (literal
    slice bounds such as `xs[0..5]` / `xs[5..10]` are compared); a `&mut` argument without a varying
    index repeated by a loop inside the scope is E0903;
  - after a spawn borrows a place, the rest of the scope may not use it (if borrowed `&mut`) or write it
    (if borrowed read-only) until `.wait()` on that job's local (E0904).
- **Detached spawns** (no enclosing `scope`) may not borrow stack, local-arena, `ctx.temp`, lock or pool
  data (E0911). Their `wait()` must be called exactly once and frees the job; a detached spawn used as a
  statement frees itself when done.

## `atomic<T>`

```vex
mut atomic<u64> hits;                      // zero-initialized; `atomic<u64> n = 5;` sets a value

void record() {
    _ = hits.add(1);
    u64 n = hits.load(MemoryOrder.acquire);
    mut u64 expected = n;
    bool swapped = hits.compare_exchange(&mut expected, n + 1, MemoryOrder.acq_rel);
}
```

- `T` is an integer type, `bool` or a pointer (E0913 otherwise).
- Methods: `load([order])`, `store(v[, order])`, `exchange(v[, order])`,
  `compare_exchange(mut T* expected, T desired[, success[, failure]])` and `compare_exchange_weak(..)`
  (returning `bool`), and on integers `add`, `sub`, `and`, `or`, `xor` (returning the previous value).
- Orders: `MemoryOrder.relaxed`, `.acquire`, `.release`, `.acq_rel`, `.seq_cst` (the default). An
  order C does not allow for the operation is E0913. The failure order defaults to the success order
  (`acq_rel` → `acquire`, `release` → `relaxed`).
- Operators, assignment and plain reads of an atomic are E0907; copying one (initializing from another
  atomic, passing or returning it by value) is E0908.
- Atomics are shared state: their methods work through read-only pointers too, but the variable holding
  the atomic must be `mut`.

## `Mutex<T>`

```vex
struct Cache { int hits; }
struct Server { Mutex<Cache> cache; }

void handle(Server* s) {
    mut Cache* c = s.cache.lock();
    defer s.cache.unlock();
    c.hits += 1;
}
```

- A mutex owns its `T`; its zero value is unlocked and holds a zero `T`. `lock()` returns `mut T*`,
  `try_lock()` returns `mut T?` (null when held), `unlock()` releases it (and panics if it is not held).
  Like atomics, mutexes work through read-only pointers but the variable must be `mut`; they cannot be
  copied (E0908).
- The pointer from `lock()` / `try_lock()` may be kept in a local of the same or an inner block only:
  storing it elsewhere, returning it, or using it after an `unlock()` of the same mutex is E0912. A
  deferred `unlock()` takes effect at block exit.
- The lock spins briefly and then yields to the OS; it is meant for short critical sections.

## Runtime

- One process-wide pool, started on first use with `VEX_WORKERS` workers (environment variable), else
  `cores - 1`; the calling thread always helps. `VEX_WORKERS=0` (and wasm targets) runs every job inline
  when it starts.
- `Parallel.worker_count()` returns the number of worker threads; `Parallel.set_worker_count(n)` sets it
  before the pool starts (it panics afterwards).
- Threads are pthreads on POSIX and Win32 threads on Windows. A panic in a job aborts the process.
- Known gaps (not checked): calls from a parallel body into functions that write shared data; aliasing
  through two pointers to the same object.
