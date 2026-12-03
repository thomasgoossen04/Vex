# Structs and methods

Vex has no classes or inheritance. You group data in `struct`s and attach behavior by writing plain
functions whose first parameter is named `self`.

## Defining and constructing structs

Struct literals name their fields (`Type { field: value }`). Any omitted field is zero-initialized.

```vex
module main;

import std.fmt;

struct Vec2 {
    f32 x;
    f32 y;
}

int main() {
    Vec2 a = Vec2 { x: 3.0, y: 4.0 };
    Vec2 b = Vec2 { x: 1.0 };           // y defaults to 0.0
    Vec2 origin = Vec2 {};              // x = 0.0, y = 0.0

    fmt.println("a=({:.1}, {:.1}) b=({:.1}, {:.1}) origin=({:.1}, {:.1})", [
        fmt.f(a.x as f64), fmt.f(a.y as f64),
        fmt.f(b.x as f64), fmt.f(b.y as f64),
        fmt.f(origin.x as f64), fmt.f(origin.y as f64),
    ]);
    return 0;
}
```

Empty marker structs can end with a semicolon: `struct Marker;` (still constructed with
`Marker {}`).

## Value semantics and equality

Structs are copied by value on assignment and parameter passing. Plain structs whose fields all
support equality automatically support `==` and `!=`:

```vex
module main;

struct Point { int x; int y; }

int main() {
    Point a = Point { x: 2, y: 5 };
    mut Point b = a;            // copies `a`
    assert(a == b, "copies are equal");

    b.x = 9;
    assert(a != b, "mutating b does not affect a");
    return 0;
}
```

Fields are never declared `mut` on the struct definition itself. A field is writable whenever the
struct value (or pointer to it) is `mut`.

## Methods

Any function in the same module whose first parameter is named `self` can be called with dot syntax
(`value.method(...)`):

- **`T self`** — receives a copy by value (good for small structs like `Vec2`).
- **`T* self`** — receives a read-only pointer (avoids copying large structs).
- **`mut T* self`** — receives a writable pointer so the method can mutate the receiver.

```vex
module main;

import std.fmt;

struct Vec2 {
    f32 x;
    f32 y;
}

f32 length_sq(Vec2* self) {
    return self.x * self.x + self.y * self.y;
}

Vec2 add(Vec2 self, Vec2 other) {
    return Vec2 { x: self.x + other.x, y: self.y + other.y };
}

void scale(mut Vec2* self, f32 factor) {
    self.x *= factor;
    self.y *= factor;
}

int main() {
    mut Vec2 v = Vec2 { x: 3.0, y: 4.0 };
    fmt.println("len^2 = {:.1}", [fmt.f(v.length_sq() as f64)]);

    v.scale(2.0);               // `v` is auto-referenced as `&mut v`
    Vec2 w = v.add(Vec2 { x: 1.0, y: -2.0 });
    fmt.println("w = ({:.1}, {:.1})", [fmt.f(w.x as f64), fmt.f(w.y as f64)]);
    return 0;
}
```

Notice two conveniences:

- Calling `v.length_sq()` or `v.scale(2.0)` automatically takes `&v` or `&mut v`. If `v` is not
  `mut`, calling a `mut Vec2* self` method is a compile error (`E0596`).
- Inside `length_sq` and `scale`, `self.x` automatically dereferences the pointer (no `->`
  operator in Vex).

Different types in the same module may share the same method name (for example `area(Circle* self)`
and `area(Rect* self)`). To expose a struct and its fields outside the module, mark both the
`struct` and the fields `pub` ([Lesson 8](tutorial:modules-and-packages)).

## Associated functions

When a function belongs to a type rather than an instance — such as a constructor or factory — prefix
its name with the type (`Type.name`):

```vex
module main;

import std.fmt;

struct Vec2 {
    f32 x;
    f32 y;
}

Vec2 Vec2.zero() {
    return Vec2 {};
}

Vec2 Vec2.from(f32 x, f32 y) {
    return Vec2 { x: x, y: y };
}

struct Box<T> {
    T value;
}

Box<T> Box<T>.create(T value) {
    return Box<T> { value: value };
}

int main() {
    Vec2 o = Vec2.zero();
    Vec2 p = Vec2.from(3.0, 4.0);
    Box<int> a = Box<int>.create(42);
    Box<int> b = Box.create<int>(7);    // type args may also go on the function

    fmt.println("o=({:.0},{:.0}) p=({:.0},{:.0}) boxes={},{}", [
        fmt.f(o.x as f64), fmt.f(o.y as f64),
        fmt.f(p.x as f64), fmt.f(p.y as f64),
        fmt.i(a.value as i64), fmt.i(b.value as i64),
    ]);
    return 0;
}
```

Associated functions live in the same module as their type (just like methods), do not take `self`,
and work on structs, enums, and `distinct` types. Importing a type from another module
(`import geom.Vec2;`) automatically makes its `pub` associated functions available — no separate
module import needed.

See [Structs and methods](spec:structs).
