# Structs and methods

Structs group named fields. Functions whose first parameter is `self` are **methods** and can be called
with dot syntax.

```vex
struct Vec2 { pub f32 x; pub f32 y; }

Vec2 add(Vec2 self, Vec2 o) {
    return Vec2 { x: self.x + o.x, y: self.y + o.y };
}

f32 len2(Vec2* self) {
    return self.x * self.x + self.y * self.y;
}

void scale(mut Vec2* self, f32 k) {
    self.x *= k;
    self.y *= k;
}

# void demo() {
mut Vec2 v = Vec2 { x: 1 };          // missing fields are zero: y = 0
v.scale(2);                          // passes &mut v
f32 l = v.len2();                    // passes &v
Vec2 w = v.add(Vec2 { x: 1, y: 1 });
# }
```

## Struct literals

`Name { field: value, ... }` builds a struct value; fields may appear in any order and the ones left
out are zero-initialized. A field whose zero value would be a null non-null pointer, interface or
function pointer (directly or inside a nested struct, array or tagged union) must be given (E0381). A
field listed twice is E0062, an unknown one E0560. Literals of imported
structs use the qualified name (`math.Vec2 { ... }`), and C structs from `@c_import` work the same way
(`c.Color { r: 255 }`).

```vex compile_fail E0381
struct Holder { int* p; int n; }
# void demo() {
Holder h = Holder { n: 1 };      // E0381: `p` would be null
# }
```

A struct may have no fields — written either with empty braces (`struct HeapAllocator : Allocator {}`)
or a semicolon (`struct HeapAllocator : Allocator;`), and constructed with `HeapAllocator {}` — for
example a stateless interface implementation; it still has size 1, like in C.

A struct may not contain itself by value, directly or through other structs (E0072); use a pointer.

A plain struct whose fields are all comparable with `==` (numbers, `bool`, `char`, `string`, pointers,
simple enums, and other plain structs; empty structs included) supports structural `==`, `!=`,
`assert_eq`, and the generic `eq` bound.

## Methods

- A function whose **first** parameter is named `self` with type `T`, `T*` or `mut T*` (`T` a struct
  or enum) is a method of `T`, callable as `value.name(args)`. `self` anywhere else is E0424; another
  `self` type is E0307.
- Methods are declared in the module that declares their type (E0593). A method is callable wherever
  its type is, without importing anything else, so allowing them elsewhere would make a type's methods
  depend on which modules happen to be in the program, and two of them could clash. To add behaviour to
  another module's type, write a plain function and call it qualified: `render.draw(&player, ...)`.
- The receiver is adjusted automatically: `&value` for `T*` receivers, `&mut value` for `mut T*`
  receivers (which need a mutable place or a `mut` pointer, else E0596), and `*ptr` for by-value
  receivers called through a pointer.
- A `T*` receiver may be a temporary, such as a call result: `make().len2()`, `os.env("HOME").is_some()`.
  The temporary lives until the end of the enclosing block. This is not allowed when the method returns
  something that could point into it (a pointer, slice, string or interface, directly or in a struct),
  or inside `spawn` (E0745); store the value in a local first. A `mut T*` receiver always needs a
  mutable place.
- Field access auto-dereferences one level of pointer: `p.x` works for `p: Vec2*`.
- Methods of different types may share a name in one module (`area(Circle* self)` and
  `area(Rect* self)`); the plain function name then refers to the first one. Two methods with the same
  name on one type are E0592; any other duplicate top-level name is E0428.
- Methods are ordinary functions: `len2(&v)` is the same call as `v.len2()`.
- Generic structs have generic methods: `void push<T>(mut Stack<T>* self, T v)`
  ([Generics](spec:generics)).

## Associated functions

A top-level function prefixed with a type name — `Ret Type.name(params)` — is an **associated function**
of that struct, enum, or `distinct` type, called through the type as `Type.name(args)`:

```vex
struct Vec2 { pub f32 x; pub f32 y; }

Vec2 Vec2.zero() { return Vec2 {}; }
Vec2 Vec2.from(f32 x, f32 y) { return Vec2 { x: x, y: y }; }

struct Box<T> { pub T value; }
Box<T> Box<T>.create(T value) { return Box<T> { value: value }; }

# void demo() {
Vec2 o = Vec2.zero();
Vec2 p = Vec2.from(3, 4);
Box<int> b = Box<int>.create(42);
Box<int> c = Box.create<int>(7);
# _ = o; _ = p; _ = b; _ = c;
# }
```

- Associated functions obey the same locality rule as methods (E0593): they must be declared in the
  module that declares their owner type, and importing the type makes its `pub` associated functions
  available without importing the module separately.
- They do not take `self` (E0424) and do not pollute the module's flat namespace, so multiple types in
  one module may each define `.create(...)`, `.zero()`, etc. Duplicate associated functions on the same
  type (or conflicting with an enum variant) are E0592.
- Generic associated functions may place type parameters on the type (`Box<T>.create`), on the function
  (`Box.create<T>`), or both, and callers may write `Box<int>.create(x)`, `Box.create<int>(x)`, or let
  type arguments be inferred.
