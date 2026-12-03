# Interfaces

An interface is a set of method signatures. A struct that declares it implements the interface can be
used through an **interface value**, which dispatches calls at run time.

```vex
interface Shape {
    f32 area(self);                 // read-only receiver
    void scale(mut self, f32 k);    // mutating receiver
}

struct Circle : Shape { pub f32 r; }          // declares the conformance: `: I1, I2`

f32 area(Circle* self) {
    return 3.14 * self.r * self.r;
}

void scale(mut Circle* self, f32 k) {
    self.r *= k;
}

f32 total(Shape[] shapes) {
    mut f32 t = 0;
    for (s in shapes) { t += s.area(); }
    return t;
}

# void demo() {
mut Circle c = Circle { r: 1 };
Shape s = &c;                    // read-only interface value
mut Shape m = &mut c;            // may call `mut self` methods
m.scale(2);
f32 a = s.area();
Shape? none = null;              // nullable
Shape pick = none ?? s;
# }
```

## Declaring and implementing

- `interface Name { Ret method(self, params...); Ret other(mut self, params...); }` lists methods; the
  receiver is written `self` (read-only) or `mut self` (mutating).
- `struct S : I1, I2 { ... }` declares that `S` implements `I1` and `I2`. The compiler checks every
  method of each interface (E0831): `S` needs a method with the same name, the same parameter and
  return types, and a compatible receiver. A `self` method accepts `S self` or `S* self`; a `mut self`
  method also accepts `mut S* self`. Naming something that is not an interface is E0404.
- Conformance is explicit only: a struct with the right methods but no `: I` does not implement `I`.
- Generic structs cannot implement interfaces (E0833).
- The method implementations may be private; the conformance is the contract.

## Interface values

- An interface value is a pair of an instance pointer and the implementation's method table, passed by
  value. It behaves like a pointer: `I` is read-only, `mut I` mutable, `I?` nullable.
- `&x` with `x: S` (or a `S*`) converts to `I`; `&mut x` / `mut S*` to `mut I`. `mut I` converts to `I`.
- Calling a `mut self` method through a read-only `I` is E0596; calling through `I?` is E0801 (unwrap
  first).
- The value carries the lifetime of what it points to: an interface value made from a local may not
  outlive it (E0515 / E0597).
- Interfaces can be used as bounds of generic type parameters (`T: Shape`), which dispatches
  statically instead ([Generics](spec:generics)).
