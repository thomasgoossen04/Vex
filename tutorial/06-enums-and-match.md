# Enums and `match`

Vex enums cover both simple C-style enumerations and tagged unions (variants that carry typed
fields). The `match` statement checks at compile time that every variant is handled.

## Simple enums

```vex
module main;

import std.fmt;

enum Direction {
    North,
    East = 10,
    South,      // 11
    West,       // 12
}

string label(Direction d) {
    match (d) {
        Direction.North => return "north",
        Direction.East  => return "east",
        Direction.South => return "south",
        Direction.West  => return "west",
    }
}

int main() {
    Direction heading = Direction.East;
    fmt.println("heading {} (value {})", [fmt.s(label(heading)), fmt.i(heading as i64)]);
    return 0;
}
```

Simple enums support `==`, `!=`, and explicit `as` casts to integer types.

## Tagged unions

Variants can carry named fields, just like small inline structs.

```vex
module main;

import std.fmt;

enum Shape {
    Circle { f32 radius },
    Rect { f32 w, f32 h },
    Point,
}

f32 area(Shape s) {
    match (s) {
        Shape.Circle { radius } => return 3.14159 * radius * radius,
        Shape.Rect { w, h }     => return w * h,
        Shape.Point             => return 0.0,
    }
}

int main() {
    Shape c = Shape.Circle { radius: 2.0 };
    Shape r = Shape.Rect { w: 3.0, h: 4.0 };
    Shape p = Shape.Point;

    fmt.println("circle={:.2} rect={:.1} point={:.1}", [
        fmt.f(area(c) as f64),
        fmt.f(area(r) as f64),
        fmt.f(area(p) as f64),
    ]);
    return 0;
}
```

- You may bind any subset of a variant's fields by name, or omit `{ ... }` if you don't need them.
- If you do not list every variant, include an `else =>` arm; otherwise the compiler reports `E0810`.

```vex compile_fail E0810
enum Light { Red, Yellow, Green }
int wait_time(Light l) {
    match (l) {
        Light.Red => return 30,
        Light.Green => return 0,
    }   // E0810: non-exhaustive match (missing `Yellow`)
}
```

## Matching by pointer

Passing `&s` or `&mut s` to `match` binds variant fields as pointers (`T*` or `mut T*`) instead of
copying them, letting you mutate payloads in place:

```vex
module main;

enum Counter {
    Active { int count },
    Stopped,
}

void tick(mut Counter* c) {
    match (c) {
        Counter.Active { count } => { *count += 1; },
        Counter.Stopped => {},
    }
}

int main() {
    mut Counter c = Counter.Active { count: 4 };
    tick(&mut c);
    match (&c) {
        Counter.Active { count } => { assert_eq(*count, 5); },
        Counter.Stopped => { assert(false, "expected Active"); },
    }
    return 0;
}
```

## `Option<T>`, `Result<T, E>`, and `Status<E>`

The standard library uses generic tagged unions in `std.core` for optional values and error
handling. By convention, import `std.core.*` so `Option`, `Result`, `Status`, and their
constructors (`some`, `none`, `ok`, `err`) can be written directly without a `core.` prefix:

```vex
module main;

import std.core.*;
import std.fmt;

Result<int, string> divide(int a, int b) {
    if (b == 0) {
        return err("division by zero");
    }
    return ok(a / b);
}

int main() {
    var r = divide(10, 2);
    match (r) {
        Result.Ok { value } => fmt.println("10 / 2 = {}", [fmt.i(value as i64)]),
        Result.Err { error } => fmt.println("error: {}", [fmt.s(error)]),
    }

    int safe = divide(10, 0) ?? -1;
    assert_eq(safe, -1);
    return 0;
}
```

> **Watch out for `break` inside `match`:** `match` lowers to a C `switch`, so `break;` inside a
> `match` arm exits the `match`, **not** an enclosing `while` or `for` loop (the compiler reports
> warning `W0005`). To exit a loop, set a `mut bool done = true;` flag or check a condition before
> the `match`.

See [Enums and `match`](spec:enums), and [Error handling](tutorial:error-handling) for `try`,
`catch`, `??`, and `errdefer`.
