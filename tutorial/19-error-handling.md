# Error handling

Vex has no exceptions. Functions that can fail return `Result<T, E>` (a value or an error) or
`Status<E>` (success or an error), and functions that may have no value return `Option<T>` or a
nullable pointer `T?`. Four small constructs keep error handling flat and explicit: `try`, `catch`,
`??`, and `errdefer`.

## Propagating errors with `try`

`try expr` unwraps `Result<T, E>` (yielding `T`) or checks `Status<E>` (yielding `void`). If `expr`
is an error, `try` returns that error immediately from the enclosing function.

```vex
module main;

import std.core.*;
import std.string;

enum ConfigError {
    Empty,
    BadNumber,
}

Result<u64, ConfigError> parse_port(string text) {
    if (text.len == 0) return err(ConfigError.Empty);
    u64 n = string.parse_u64(text, 10) catch {
        return err(ConfigError.BadNumber);
    };
    return ok(n);
}

Result<u64, ConfigError> double_port(string text) {
    u64 port = try parse_port(text);
    return ok(port * 2);
}

int main() {
    assert_eq(double_port("8080").unwrap(), 16160 as u64);
    assert(double_port("").unwrap_err() == ConfigError.Empty);
    assert(double_port("abc").unwrap_err() == ConfigError.BadNumber);
    return 0;
}
```

`try` works seamlessly between `Result<T, E>` and `Status<E>` as long as the error type `E` matches:
a `Status<E>` function can `try` a `Result<T, E>` call, and a `Result<T, E>` function can `try` a
`Status<E>` call.

## Handling errors with `catch`

When you want to handle or translate an error instead of propagating it directly, attach `catch`.
A `catch` handler must leave the current flow (`return`, `break`, `continue`, `panic`, or a `{ ... }`
block that never falls through):

- `expr catch return ...;` handles an error in one line.
- `expr catch (e) { ... }` binds the error value to `e` (the trailing `;` after `{ ... }` is optional).
- `expr catch { ... }` omits `(e)` when you do not need the error value.

```vex
module main;

import std.core.*;
import std.string;

int parse_port_or_neg(string text) {
    u64 port = string.parse_u64(text, 10) catch (e) {
        _ = e;
        return -1;
    }
    return port as int;
}

u64 sum_valid_ports(string[] items) {
    mut u64 total = 0;
    for (item in items) {
        u64 port = string.parse_u64(item, 10) catch continue;
        total += port;
    }
    return total;
}

int main() {
    assert_eq(parse_port_or_neg("8080"), 8080);
    assert_eq(parse_port_or_neg("bad"), -1);

    string[3] inputs = ["80", "nope", "443"];
    assert_eq(sum_valid_ports(inputs), 523 as u64);
    return 0;
}
```

## Fallback values with `??`

The fallback operator `??` works on `Option<T>`, `Result<T, E>`, and nullable pointers `T?`: it
unwraps the left-hand side if present/Ok, or evaluates the right-hand side lazily otherwise.

```vex
module main;

import std.core.*;
import std.string;

Option<int> find_positive(int[] xs) {
    for (x in xs) {
        if (x > 0) return some(x);
    }
    return none();
}

int main() {
    int[3] a = [-2, 0, 7];
    int[2] b = [-5, -1];

    assert_eq(find_positive(a) ?? 42, 7);
    assert_eq(find_positive(b) ?? 42, 42);
    assert_eq(string.parse_u64("443", 10) ?? 80, 443 as u64);
    assert_eq(string.parse_u64("nope", 10) ?? 80, 80 as u64);
    return 0;
}
```

## Rolling back on error with `errdefer`

`defer` runs on every exit from a scope, which is ideal for temporary resources that belong to the
current function. Constructors and loaders, however, allocate resources they intend to **return** on
success and only want to free if a later step fails.

`errdefer` runs in LIFO order **only** when the enclosing function returns an `Err` (via `return
err(...)`, `return Status.Err { ... }`, or `try`). On a normal `ok(...)` / `Status.Ok` return,
`errdefer` is skipped.

```vex
module main;

import std.core.*;
import std.mem;

struct Pair {
    mut int* a;
    mut int* b;
}

Result<Pair, string> make_pair(bool fail_second) {
    mut int* a = mem.create<int>(ctx.allocator) catch {
        return err("oom");
    };
    errdefer mem.destroy(ctx.allocator, a);
    *a = 10;

    if (fail_second) return err("second failed");

    mut int* b = mem.create<int>(ctx.allocator) catch {
        return err("oom");
    };
    *b = 20;
    return ok(Pair { a: a, b: b });
}

int main() {
    assert(make_pair(true).is_err());

    Pair p = make_pair(false).unwrap();
    defer mem.destroy(ctx.allocator, p.a);
    defer mem.destroy(ctx.allocator, p.b);
    assert_eq(*p.a + *p.b, 30);
    return 0;
}
```

For the full specification of `try`, `catch`, `??`, and `errdefer`, see the
[Error handling](spec:error-handling) chapter of the language reference.
