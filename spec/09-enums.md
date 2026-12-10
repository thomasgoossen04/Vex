# Enums and `match`

An enum is either a **simple enum** (named integer constants) or a **tagged union** (variants that
carry fields). `match` takes them apart.

```vex
pub enum Color { Red, Green = 10, Blue }      // Blue = 11

pub enum Shape {
    Circle { f32 r },
    Rect { f32 w; f32 h },
    Point,
}

f32 area(Shape s) {
    match (s) {
        Shape.Circle { r } => return 3.14159 * r * r,
        Shape.Rect { w, h } => return w * h,
        Shape.Point => return 0.0,
    }
}

# void demo() {
Color c = Color.Green;
Shape s = Shape.Rect { w: 2, h: 3 };
f32 a = area(s);
int code = c as int;                          // 10
# }
```

## Simple enums

- Variants are `Name` or `Name = constant`; without a value a variant is one more than the previous
  (the first is 0). They are referred to as `Enum.Variant`.
- A simple enum is a 32-bit integer in memory and converts to and from integers with `as`.
- `==` and `!=` compare simple enums.

## Tagged unions

- A variant may carry fields: `Name { Type field; ... }` (fields separated by `;` or `,`). An enum with
  at least one such variant is a tagged union: a value holds exactly one variant.
- Construct a variant with a literal, `Shape.Circle { r: 1 }`; omitted fields are zero (fields that
  cannot be zero must be given, E0381, as in [struct literals](spec:structs/struct-literals)). A variant with
  fields used without `{ ... }` is E0063.
- Enums may be generic: `enum Maybe<T> { Just { T v }, Nothing }` ([Generics](spec:generics)).
  `std.core` defines `Option<T>`, `Result<T, E>` and `Status<E>` this way.
- Zeroed memory (an omitted struct field, a `mut` local without an initializer, a fresh array element) holds
  the variant with tag zero: the first one declared, with zero fields. `Option<T>` declares `None` first, so a
  zeroed `Option` is `None`. A zeroed `Result<T, E>` is `Ok` and a zeroed `Status<E>` is `Status.Ok`.
  So a value of a tagged union whose first variant holds a non-null pointer cannot be zero-initialized
  (E0381).

## `match`

```vex
# enum Shape { Circle { f32 r }, Rect { f32 w; f32 h }, Point }
void grow(mut Shape* s) {
    match (s) {                               // through a pointer: bindings are pointers
        Shape.Circle { r } => *r += 1,
        Shape.Rect { w, h } => {
            *w += 1;
            *h += 1;
        }
        else => {}
    }
}

string describe(int n) {
    match (n) {
        0 => return "zero",
        1 => return "one",
        else => return "many",
    }
}
```

- `match (value) { pattern => body, ... }` runs the first arm whose pattern matches. A body is a
  statement: a block, an expression statement, `return`, `break`, `continue`, or a nested `if` / `match`
  / loop. Arms are separated by `,` (optional after a block).
- Patterns:
  - `Enum.Variant` for a variant without fields, or to match it without binding fields;
  - `Enum.Variant { a, b }` binds fields by name (`{ a, .. }` binds some of them);
  - a constant expression (integers, characters, `true` / `false`, simple enum variants) compared with
    `==`;
  - `else` matches anything.
- Matching on an enum value binds copies of the fields. Matching through a pointer (`match (&s)`,
  `match (ptr)`) binds `T*` (or `mut T*` through a mutable pointer), so fields can be changed in place.
- `match` on an enum or `bool` must be exhaustive: every variant covered, or an `else` arm (E0810). An
  arm that can never match (a duplicate, or anything after `else`) is E0811.
- `break` inside a `match` arm exits the `match`, not an enclosing loop, and triggers warning W0005
  (unless inside a nested loop within the arm). Set a `mut bool` flag and `break` after the `match`,
  or use `return`.
