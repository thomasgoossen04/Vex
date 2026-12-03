# Functions and control flow

Functions look like C functions, declaration order does not matter (no forward declarations), and
conditions are strictly `bool`.

## Functions

A function specifies its return type, name, and parameter list. Functions that return nothing use
`void`.

```vex
module main;

import std.fmt;

int main() {
    // `square` is declared below — order within a module does not matter.
    int result = square(7);
    fmt.println("7^2 = {}", [fmt.i(result as i64)]);

    // Non-void return values must be used or explicitly discarded with `_ =`.
    _ = square(3);
    return 0;
}

int square(int x) {
    return x * x;
}
```

Every path through a non-`void` function must return a value (`E0318`), and ignoring a non-`void`
call without `_ =` produces warning `W0002`.

## `if`, `while`, and `for`

Parentheses around conditions are required, and conditions must evaluate to `bool` (integers and
pointers are never implicitly truthy).

```vex
module main;

import std.fmt;

int main() {
    // Half-open range: 0, 1, 2, 3, 4
    for (i in 0..5) {
        if (i % 2 == 0) {
            fmt.println("{} is even", [fmt.i(i as i64)]);
        } else {
            fmt.println("{} is odd", [fmt.i(i as i64)]);
        }
    }

    // While loop
    mut int n = 3;
    while (n > 0) {
        n -= 1;
    }

    // C-style three-part for loop with `continue` and `break`
    mut int sum = 0;
    for (mut int i = 0; i < 10; i += 1) {
        if (i % 2 != 0) { continue; }
        if (i == 8) { break; }
        sum += i;
    }
    fmt.println("sum = {}", [fmt.i(sum as i64)]);
    return 0;
}
```

Notice what Vex intentionally omits compared to C:

- No `++` or `--` — write `i += 1` or `i -= 1`.
- No ternary `?:` — use `if`/`else`.
- No `switch` — Vex has exhaustive `match` for enums ([Lesson 6](tutorial:enums-and-match)).
- No `do/while` or `goto`.

## Cleanup with `defer`

`defer` schedules a statement (or block) to run when the enclosing block exits — whether via normal
fallthrough, `return`, `break`, or `continue`. Multiple `defer`s in the same block execute in
**reverse (LIFO)** order.

```vex
module main;

import std.io;

void trace() {
    io.println("1: enter");
    defer io.println("4: first defer runs last");
    io.println("2: middle");
    defer io.println("3: second defer runs first");
}

int main() {
    trace();
    return 0;
}
```

`defer` is how Vex pairs resource creation with cleanup (arenas, files, mutexes) without destructors
or exceptions.

See [Statements and control flow](spec:statements) and [Expressions and literals](spec:expressions).
