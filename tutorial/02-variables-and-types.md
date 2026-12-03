# Variables, types, and mutability

Vex puts types before names like C, makes variables immutable by default, and requires explicit
casts whenever a conversion could lose information.

## Primitive types

| Category | Types |
|----------|-------|
| Signed integers | `i8`, `i16`, `i32` (alias `int`), `i64`, `isize` |
| Unsigned integers | `u8` (alias `byte`), `u16`, `u32` (alias `uint`), `u64`, `usize` |
| Floating point | `f32` (alias `float`), `f64` (alias `double`) |
| Other | `bool`, `char`, `string`, `void` |

Integer literals support decimal (`42`), hex (`0xFF`), binary (`0b1010`), and underscores
(`1_000_000`). Character literals like `'a'` have type `u8`.

## Immutable by default, `mut` to change

A variable declared without `mut` cannot be reassigned and must be initialized. Prefix the
declaration with `mut` when you want to modify it; an uninitialized `mut` variable starts at zero.

```vex
module main;

import std.fmt;

int main() {
    int max_hp = 100;           // immutable
    mut int hp = max_hp;        // mutable
    mut int bonus;              // mutable, zero-initialized (0)
    f32 speed = 2.5;
    bool active = true;
    string name = "Ayla";
    var level = 1;              // `var` infers the type (`int`)

    hp -= 25;
    bonus += 10;

    fmt.println("{} (lv {}): hp {}/{}, speed {:.1}, active {}", [
        fmt.s(name),
        fmt.i(level as i64),
        fmt.i((hp + bonus) as i64),
        fmt.i(max_hp as i64),
        fmt.f(speed as f64),
        fmt.b(active),
    ]);
    return 0;
}
```

Attempting to assign to an immutable variable is a compile-time error (`E0384`):

```vex compile_fail E0384
void demo() {
    int lives = 3;
    lives -= 1;     // E0384: cannot assign to immutable variable `lives`
}
```

`var` works for local variables (including `mut var x = 0;`) when the initializer determines the
type. There is no `const` keyword — immutability is the default.

## Globals

Module-level variables follow the same `mut` rule and must have constant initializers:

```vex
module main;

import std.fmt;

f64 GRAVITY = 9.81;
mut int tick_count = 0;

int main() {
    tick_count += 1;
    fmt.println("g = {:.2}, ticks = {}", [fmt.f(GRAVITY), fmt.i(tick_count as i64)]);
    return 0;
}
```

## Conversions and `as`

Vex only converts implicitly when no precision or sign can be lost:

- Same-sign widening (`i8` → `i32` → `i64`, `u8` → `u32` → `u64`)
- Unsigned to a strictly wider signed type (`u8` → `i16`, `u16` → `i32`)
- `f32` → `f64`
- Numeric literals adapt to the expected type (`f32 x = 1.5;`, `u8 b = 255;`)

Every narrowing, sign-changing, or int/float conversion must be written explicitly with `as`:

```vex
module main;

import std.fmt;

int main() {
    u8 small = 200;
    int widened = small;            // implicit widening (u8 -> int)
    f64 ratio = widened as f64 / 4.0;
    int truncated = ratio as int;   // explicit narrowing (f64 -> int)

    fmt.println("widened={}, ratio={:.1}, truncated={}", [
        fmt.i(widened as i64),
        fmt.f(ratio),
        fmt.i(truncated as i64),
    ]);
    return 0;
}
```

## Distinct types

When plain integers or floats represent different domain concepts (IDs, units, indices), declare a
zero-cost nominal type with `distinct`:

```vex
module main;

distinct EntityId u32;
distinct Meters f32;

int main() {
    EntityId a = 1;                 // untyped literals adapt to the distinct type
    EntityId b = a + 2;             // same-type arithmetic and comparisons work
    assert(a != b);

    Meters dist = 12.5;
    f32 raw = dist as f32;          // explicit `as` to convert to or from the base type
    assert(raw > 10.0);
    return 0;
}
```

Mixing a `distinct` type with its base type or another `distinct` type is a compile-time error, so
swapping an `EntityId` and a `u32` (or `Meters` and `Seconds`) is caught before the program runs.

See [Types](spec:types) and [Variables and mutability](spec:mutability) for the complete rules.
