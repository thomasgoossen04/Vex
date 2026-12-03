# Pointers and null safety

Vex separates **non-null pointers** from **nullable pointers** in the type system, and tracks
mutability separately for the pointee and the pointer variable itself.

## Non-null pointers: `T*` and `mut T*`

- `T*` is a non-null pointer to a **read-only** `T`. Take one with `&x`.
- `mut T*` is a non-null pointer to a **writable** `T`. Take one with `&mut x` (requires `x` to be
  `mut`).
- `T* mut` (with `mut` *after* the type) is a reassignable pointer variable whose pointee is still
  read-only.

```vex
module main;

import std.fmt;

struct Counter { int value; }

void increment(mut Counter* c) {
    c.value += 1;
}

int read_value(Counter* c) {
    return c.value;
}

int main() {
    mut Counter a = Counter { value: 10 };
    Counter b = Counter { value: 20 };

    // Call sites must write `&mut` explicitly for `mut T*` parameters.
    increment(&mut a);

    // `cur` can be pointed somewhere else, but cannot mutate what it points to.
    Counter* mut cur = &a;
    fmt.println("first = {}", [fmt.i(read_value(cur) as i64)]);
    cur = &b;
    fmt.println("second = {}", [fmt.i(read_value(cur) as i64)]);
    return 0;
}
```

Calling `increment(&a)` without `&mut`, or taking `&mut b` on an immutable variable, is caught at
compile time (`E0596`):

```vex compile_fail E0596
void bump(mut int* p) { *p += 1; }
void demo() {
    int x = 1;
    bump(&mut x);   // E0596: `x` is immutable
}
```

## Nullable pointers: `T?`

A pointer that may be `null` has type `T?` (or `mut T?` for a nullable pointer to writable data).
`T*` and `null` both convert implicitly to `T?`, and pointers imported from C headers are nullable
by default.

You **cannot** dereference, access fields on, or call methods on a `T?` directly (`E0801`):

```vex compile_fail E0801
struct Player { int hp; }
int bad(Player? p) {
    return p.hp;    // E0801: cannot access field on nullable pointer `Player?`
}
```

Instead, unwrap `T?` with `if (T* p = maybe)` (or `if (var p = maybe)`) or supply a non-null
fallback with `??`:

```vex
module main;

import std.fmt;

struct Player { string name; int hp; }

Player? find_by_name(Player[] players, string name) {
    for (i in 0..players.len) {
        if (players[i].name == name) {
            return &players[i];
        }
    }
    return null;
}

int main() {
    Player[2] party = [
        Player { name: "Ayla", hp: 80 },
        Player { name: "Crono", hp: 95 },
    ];
    Player guest = Player { name: "Guest", hp: 10 };

    // 1. Unwrap with `if`
    if (Player* p = find_by_name(party, "Ayla")) {
        fmt.println("Found {} with {} hp", [fmt.s(p.name), fmt.i(p.hp as i64)]);
    }

    // 2. Provide a fallback with `??`
    Player* other = find_by_name(party, "Frog") ?? &guest;
    fmt.println("Fallback: {}", [fmt.s(other.name)]);
    return 0;
}
```

For a nullable pointer variable that you want to reassign (such as walking a linked list), put `mut`
after the `?`: `Node? mut cur = head;`.

See [Pointers and null safety](spec:null-safety).
