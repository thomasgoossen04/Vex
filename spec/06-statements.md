# Statements and control flow

```vex
# void demo(int[] scores, int limit) {
mut int total = 0;
for (s in scores) {
    if (s < 0) continue;
    total += s;
    if (total > limit) break;
}

mut int n = 10;
while (n > 0) { n -= 3; }

for (mut int i = 0; i < 4; i += 1) { total += i; }
for (i in 0..4) { total += i; }
# }
```

## Statements

- Blocks `{ ... }` introduce a scope. A name may not be declared twice in one scope (E0128); an inner
  block may shadow an outer name.
- Declarations: `T name = expr;`, `mut T name;`, `var name = expr;` ([Mutability](spec:mutability)).
- Expression statements: assignments and calls. Ignoring the result of a non-`void` call is warning
  W0002; write `_ = f();` to discard it on purpose.
- `if (cond) stmt [else stmt]`, `while (cond) stmt`, `break;`, `continue;` (E0268 outside a loop),
  `return [expr];`.
- `match` and `for` are described in [Enums and match](spec:enums) and below.
- Conditions must be `bool` (E0308): there is no implicit pointer or integer truthiness.
- A non-`void` function must return on every path (E0318). Statements after `return`, `break`,
  `continue` or `panic` are unreachable (warning W0001).

## `if` with unwrap

`if (T* name = maybe) { ... }` tests a nullable pointer and binds the non-null value inside the
`then` branch ([Null safety](spec:null-safety)). `if (var name = maybe)` infers the type.

## `for` loops

| Form | Iterates |
|------|----------|
| `for (i in a..b)` | integers `a`, `a + 1`, ..., `b - 1` (half-open range; a literal bound takes the other bound's type, so `0..xs.len` is `usize`) |
| `for (x in items)` | elements of an array, slice or string (by value; string elements are `u8`) |
| `for (i, x in items)` | index (`usize`) and element |
| `for (p* in items)` / `for (i, mut p* in items)` | a pointer to each element (`T*` / `mut T*`) |
| `for (init; cond; step)` | C-style loop |

`mut p*` needs a mutable array or slice. The loop variables are new bindings scoped to the loop body.

## `defer`

`defer stmt;` runs `stmt` when control leaves the enclosing block, in reverse order of registration,
on every exit: falling off the end, `return`, `break` and `continue`.

```vex
import std.io;

# void demo() {
for (i in 0..3) {
    defer io.println("end of iteration");   // runs before every next iteration
    if (i == 1) continue;
    io.println("body");
}
# }
```

- A `return` value is evaluated **before** the deferred statements run.
- `return`, `break`, `continue`, `try`, `with` and `errdefer` may not appear directly inside a deferred statement (E0805).
- Inside a loop body, `defer` runs at the end of each iteration.

## `errdefer`

`errdefer stmt;` is a `defer` that runs only when the enclosing function exits with a failure (`try`
propagating a failure, or `return` of a failed `Result` / `None` `Option` / failed `Status`).

```vex
import std.core.*;

enum LoadError { Bad }
struct Handle { int fd; }
void close(mut Handle* self) { self.fd = -1; }
Result<Handle, LoadError> open_handle() { return ok(Handle { fd: 3 }); }
Status<LoadError> read_header(Handle* h) { return Status.Ok; }

Result<Handle, LoadError> load() {
    mut Handle h = try open_handle();
    errdefer h.close();             // runs only if `load` returns an error
    try read_header(&h);
    return ok(h);
}
```

- Only valid in functions returning `Option`, `Result` or `Status` (E0884); not inside `defer` /
  `errdefer` (E0805) or `parallel for` (E0906).
- Runs interleaved with `defer` and `with` restores in reverse registration order on failure exits.
- Normal block exit, `break` and `continue` discard it without running it.

## `with`

`with place = expr;` (or a compound assignment such as `with place += expr;`) saves the current
value of `place`, assigns the new value, and restores the saved value when control leaves the
enclosing block — following the exact same exit and reverse-ordering rules as `defer`.

```vex
context {
    int depth = 0;
}

void nested() {
    with ctx.depth += 1;        // restored on every exit of this block
}
```

- `place` must be a mutable assignable place and not an `atomic<T>` (E0806). It is evaluated once;
  for places with sub-expressions (such as `xs[i()].f`), its address is captured once and reused on
  restore.
- On a `ctx` field, `with` counts as restoring the field in the same block, so storing a pointer to
  a local or local arena (`with ctx.allocator = &mut local_alloc;`) is accepted without E0597/E0598.
- Not allowed inside a `defer` (E0805). To limit a `with` to part of a function, wrap it in `{ ... }`.
