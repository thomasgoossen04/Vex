# Context and concurrency

Vex provides an implicit per-thread **context** (`ctx`) for ambient services like allocators and
logging, plus structured concurrency (`parallel for`, `scope`/`spawn`, `atomic<T>`, and `Mutex<T>`)
with compile-time data-race checks.

## The implicit context (`ctx`)

Every function has access to `ctx`. Built-in and standard fields include `ctx.allocator` (the
default heap allocator), `ctx.temp` (a per-thread scratch `mut Arena*`), and `std.log`'s
`ctx.level` / `ctx.log_sink`.

Modules can add their own fields with a `context { ... }` block. To temporarily override a field
for a block (including with a pointer to a local, such as `with ctx.allocator = &mut arena;`), use
`with` — it saves the previous value, assigns the new one, and restores it on every exit from the
block:

```vex
module main;

import std.fmt;

pub context {
    int indent = 0;
}

void log_line(string msg) {
    fmt.println("[indent={}] {}", [fmt.i(ctx.indent as i64), fmt.s(msg)]);
}

int main() {
    log_line("outer");
    {
        with ctx.indent = 2;
        log_line("inner");
    }
    log_line("back to outer");
    return 0;
}
```

Every spawned job starts with a copy of its parent's `ctx`, so changes inside a worker stay local
to that worker.

## Data parallelism: `parallel for`

`parallel for` splits a loop across the worker pool. To prevent data races at compile time, the
loop body may only write to:

- its element binding (`mut p*`),
- an output slice indexed by the loop index (`out[i]`),
- a declared `reduce` variable (`+`, `*`, `min`, `max`, `&`, `|`, `^`, `&&`, `||`),
- `ctx`, atomics, or mutex-guarded data.

Writing any other outer variable is rejected at compile time (`E0902`), and `break`/`return` are
disallowed inside `parallel for` (`E0906`).

```vex
module main;

int main() {
    mut int[8] xs = [1, 2, 3, 4, 5, 6, 7, 8];

    // Mutate elements in place across workers:
    parallel for (mut p* in xs) {
        *p *= 2;
    }

    // Parallel reduction:
    mut int total = 0;
    parallel for (x in xs) reduce(+: total) {
        total += x;
    }

    assert_eq(total, 72);
    return 0;
}
```

## Task parallelism: `scope` and `spawn`

A `scope { ... }` block spawns concurrent jobs and automatically waits for all of them before
leaving the block. Because the scope joins before locals go out of scope, scoped spawns may safely
borrow disjoint locals:

```vex
module main;

int sum_slice(int[] xs) {
    mut int total = 0;
    for (x in xs) { total += x; }
    return total;
}

int main() {
    int[6] data = [1, 2, 3, 4, 5, 6];
    mut int left = 0;
    mut int right = 0;

    scope {
        Job<int> j = spawn sum_slice(data[0..3]);
        right = sum_slice(data[3..6]);
        left = j.wait();
    }

    assert_eq(left + right, 21);
    return 0;
}
```

The compiler rejects overlapping mutable borrows across spawns in the same scope (`E0903`) and
touching a borrowed place before `.wait()` or the end of the scope (`E0904`). Spawning outside a
`scope` creates a detached `Job<T>` that must not borrow local variables (`E0911`).

## `atomic<T>` and `Mutex<T>`

For shared mutable state across threads:

- `atomic<T>` (for integers, `bool`, and pointers) is accessed exclusively through methods
  (`.load()`, `.store()`, `.add()`, `.sub()`, `.cas()`, etc.) — plain operators are rejected
  (`E0907`).
- `Mutex<T>` wraps the data it protects. `.lock()` returns a `mut T*` that cannot escape the
  locking block or be used after `.unlock()` (`E0912`). Always pair `.lock()` with
  `defer m.unlock();`.

```vex
module main;

struct Shared {
    atomic<u64> hits;
    Mutex<int> total;
}

int main() {
    mut Shared s;

    parallel for (i in 0..10) {
        _ = s.hits.add(1);
        mut int* t = s.total.lock();
        defer s.total.unlock();
        *t += i as int;
    }

    assert_eq(s.hits.load(), 10);
    mut int* final_total = s.total.lock();
    defer s.total.unlock();
    assert_eq(*final_total, 45);
    return 0;
}
```

Set `VEX_WORKERS=0` in the environment to run all parallel loops and spawns inline on one thread
when debugging.

See [Context and concurrency](spec:concurrency).
