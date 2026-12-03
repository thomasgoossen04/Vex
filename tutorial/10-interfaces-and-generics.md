# Interfaces and generics

Vex gives you two tools for abstraction: **interfaces** for runtime polymorphism (fat pointers with
a vtable) and **generics** for compile-time monomorphization (zero runtime overhead).

## Interfaces

An `interface` lists the methods a type must implement. Structs declare conformance explicitly with
`: InterfaceName`.

```vex
module main;

import std.fmt;

interface Shape {
    f32 area(self);
    void scale(mut self, f32 factor);
}

struct Circle : Shape { f32 r; }
struct Rect : Shape { f32 w; f32 h; }

f32 area(Circle* self) { return 3.14159 * self.r * self.r; }
void scale(mut Circle* self, f32 factor) { self.r *= factor; }

f32 area(Rect* self) { return self.w * self.h; }
void scale(mut Rect* self, f32 factor) { self.w *= factor; self.h *= factor; }

void print_area(Shape s) {
    fmt.println("area = {:.2}", [fmt.f(s.area() as f64)]);
}

int main() {
    mut Circle c = Circle { r: 2.0 };
    mut Rect r = Rect { w: 3.0, h: 4.0 };

    // A pointer to a conforming struct converts to `Shape` (read-only) or `mut Shape`.
    print_area(&c);
    print_area(&r);

    mut Shape ms = &mut c;
    ms.scale(2.0);
    print_area(ms);

    // Interfaces can also be nullable (`Shape?`).
    Shape? maybe = null;
    if (Shape s = maybe) { print_area(s); }
    return 0;
}
```

- `Shape` is a non-null read-only interface value (`&c`); `mut Shape` allows calling `mut self`
  methods (`&mut c`).
- Generic structs cannot implement interfaces (`E0833`).

## Generic functions and structs

Write type parameters in `<...>` after the function or struct name. Generic bodies are type-checked
**once** against their declared bounds, then monomorphized for each concrete type.

Built-in bounds:

- `eq`: supports `==` and `!=` (all primitives, simple enums, and plain structs whose fields are `eq`).
- `ord`: supports `<`, `<=`, `>`, `>=` (and implies `eq`).
- `num`: supports `+`, `-`, `*`, `/` (and implies `ord`).
- Any `interface` name, combined with `+` (for example `T: ord + Printable`).

```vex
module main;

import std.fmt;

T clamp_val<T: ord>(T x, T lo, T hi) {
    if (x < lo) { return lo; }
    if (x > hi) { return hi; }
    return x;
}

struct Stack<T> {
    T[8] items;
    usize len;
}

void push<T>(mut Stack<T>* self, T value) {
    self.items[self.len] = value;
    self.len += 1;
}

T pop<T>(mut Stack<T>* self) {
    self.len -= 1;
    return self.items[self.len];
}

int main() {
    // Type arguments are inferred from arguments or expected types.
    int c = clamp_val(15, 0, 10);
    f64 f = clamp_val(-2.5, 0.0, 1.0);
    assert_eq(c, 10);
    assert(f == 0.0, "clamped to 0.0");

    mut Stack<int> s = Stack<int> {};
    s.push(10);
    s.push(20);
    fmt.println("popped {}", [fmt.i(s.pop() as i64)]);
    return 0;
}
```

When neither the arguments nor the expected type determine a type parameter (for example
`var x = none();`), supply it explicitly: `var x = none<int>();`.

See [Interfaces](spec:interfaces) and [Generics](spec:generics).
