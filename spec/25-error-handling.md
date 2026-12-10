# Error handling

Vex has no exceptions. A failure the program should handle is a value of one of three `std.core` types,
and a broken invariant is a bug that stops the program (`assert`, `panic`,
[Safety checks](spec:safety-checks)).

| Type | Success | Failure | Use it for |
|------|---------|---------|------------|
| `Option<T>` | `Some { T value }` | `None` | a value that may be missing |
| `Result<T, E>` | `Ok { T value }` | `Err { E error }` | a value, or an error saying why there is none |
| `Status<E>` | `Ok` | `Err { E error }` | an operation that produces nothing but can fail |

Three pieces of syntax work on them: `try` passes a failure up to the caller, `catch` handles it in
place, and `??` replaces it with a default value.

```vex
import std.core.*;
import std.string;

enum ConfigError { Missing, BadNumber, OutOfRange }

Result<u64, ConfigError> parse_port(string text) {
    u64 port = string.parse_u64(text, 10) catch return err(ConfigError.BadNumber);
    if (port > 65535) return err(ConfigError.OutOfRange);
    return ok(port);
}

Result<u64, ConfigError> port_from(Option<string> setting) {
    string text = setting ?? "8080";      // a default for a missing value
    u64 port = try parse_port(text);      // a failure returns from `port_from`
    return ok(port);
}
```

## `try`

`try e` evaluates `e`, an `Option`, `Result` or `Status`. On success it is the payload (`value`; nothing
for a `Status`). On failure the enclosing function returns at once, passing the failure up; pending
`defer` statements run as for any `return`.

```vex
import std.core.*;

Option<u32> digit(u8 c) {
    if (c < '0' || c > '9') return none();
    return some((c - '0') as u32);
}

Option<u32> two_digits(u8 a, u8 b) {
    return some(try digit(a) * 10 + try digit(b));
}
```

What the failure may pass into is decided by the function's return type (E0881 otherwise):

| Operand | Enclosing function returns |
|---------|----------------------------|
| `Option<T>` | any `Option<U>` |
| `Result<T, E>` or `Status<E>` | any `Result<U, E>` or `Status<E>`, with the same `E` |

The error type is never converted implicitly: when the caller's error type differs, convert with
`catch`. A `try` in a `void` function or a test is E0881 as well.

```vex
import std.core.*;
import std.mem.AllocError;
import std.string.builder.StringBuilder;

@view                                     // the result is a view of `out`
Result<string, AllocError> join(mut StringBuilder* out, string a, string b) {
    out.clear();
    try out.append(a);                    // a `Status<AllocError>`: nothing to keep
    try out.append_byte('/');
    try out.append(b);
    return ok(out.view());
}
```

## `catch`

`e catch handler` and `e catch (name) handler` evaluate `e` like `try`. On success the expression is the
payload; on failure the handler runs, with `name` bound to the error (a `Result` or `Status` only: an
`Option` has none to bind, E0880).

The handler is a block, or one of `return [value]`, `break`, `continue` and `panic(msg)`. It must not
fall through (E0883): control never continues past a failed `catch`. A `break` inside a `match` in the
handler only leaves the `match` ([`break` in a `match`](spec:enums)), so it does not count.

```vex
import std.core.*;
import std.io;
import std.string;

enum AppError { BadInput }

Result<u64, AppError> parse(string s) {
    return ok(string.parse_u64(s, 10) catch return err(AppError.BadInput));
}

u64 sum_numbers(string[] items) {
    mut u64 total = 0;
    for (s in items) {
        u64 n = string.parse_u64(s, 10) catch continue;   // skip what does not parse
        total += n;
    }
    return total;
}

int run(string arg) {
    u64 n = parse(arg) catch (e) {
        io.eprintln("not a number");
        return 1;
    }                                     // the `;` after a handler block is optional
    return n as int;
}
```

## `??` with a default

`e ?? fallback` on an `Option<T>` or `Result<T, E>` is the payload on success and `fallback` otherwise.
`fallback` is either a `T` or another value of `e`'s own type (the result then stays wrapped), and it is
only evaluated when `e` failed. A `Status` has no value to fall back from (E0880). On nullable pointers
`??` keeps its meaning from [Pointers and null safety](spec:null-safety).

```vex
import std.core.*;
import std.os;
import std.string;

u64 workers() {
    string text = os.env("WORKERS") ?? "4";
    return string.parse_u64(text, 10) ?? 4;
}

Option<string> config_dir() {
    return os.env("APP_CONFIG") ?? os.env("XDG_CONFIG_HOME");
}
```

## `errdefer`

When a function acquires a resource that it returns on success but must release on failure, register
the cleanup with `errdefer stmt;` (see [`errdefer`](spec:statements/errdefer)):

- Runs only when the enclosing function exits with a failure (`try` failure or a `return` whose value
  is `Err` / `None`), interleaved with `defer` and `with` in reverse registration order.
- Normal block exit, `break` and `continue` discard it.
- Only allowed in functions returning `Option`, `Result` or `Status` (E0884).

## Where `try` and `catch` may appear

Both run exactly once, in order, as part of the statement that contains them. They are rejected
(E0882) where that would not hold:

- in a `while` condition or a C-style `for` header (`for (init; cond; step)`);
- on the right side of `&&`, `||` or `??`, which is not always evaluated;
- in an assertion (`assert`, `debug_assert`, `assert_eq`), whose condition must not change control flow;
- outside a function body (global and `context` initializers).

`try` is also rejected inside a `defer` (E0805) and inside a `parallel for` body (E0906), since neither
can return; a `catch` with a `continue` handler is the way to skip an element there.

```vex compile_fail E0882
import std.core.*;

Option<int> next_item() { return none(); }

Option<int> sum_all() {
    mut int total = 0;
    while ((try next_item()) > 0) { total += 1; }
    return some(total);
}
```

Pull the call into its own statement instead, inside the loop.

## Choosing a type

- Return `Option<T>` when "nothing" needs no explanation (a lookup, a parse of an optional field).
- Return `Result<T, E>` when the caller may want to know why. Make `E` a small `enum`, one per module or
  subsystem, and convert between them with `catch (e) return err(...)` at the boundary.
- Return `Status<E>` from operations that produce nothing.
- Use `assert` and `panic` for conditions that only a bug can cause; use `.unwrap()` / `.expect(msg)`
  where a failure is impossible by construction or in tests.
