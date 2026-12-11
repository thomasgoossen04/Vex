# Attributes and reflection

Attributes attach compile-time data to functions, structs and fields. `@collect`, `@fields` and `@schema` read that
data back as ordinary constant tables: no runtime reflection, no registration code.

```vex
struct Req { string url; }
struct Resp { int status; }

attribute Route for fn(mut Req*) -> Resp { string path; int weight; }   // tags matching functions
attribute Component for struct { string tag; }                           // tags structs
attribute Serialize { string key; }                                      // plain: fields (and any item)

@Route("/") Resp index(mut Req* r) {
    return Resp { status: 200 };
}

@Route(path: "/about", weight: 2) Resp about(mut Req* r) {
    return Resp { status: 200 };
}

@Component("pos") struct Pos {
    @Serialize("px") f32 x;
    f32 y;
}

Resp dispatch(mut Req* req) {
    for (r in @collect(Route)) {             // Route.Entry { Route attr; string name; fn(mut Req*) -> Resp func; }
        if (r.attr.path == req.url) {
            return r.func(req);
        }
    }
    return Resp { status: 404 };
}

# void demo() {
for (c in @collect(Component)) { _ = c.size; }     // { Component attr; string name; usize size; usize align; }
for (f in @fields(Pos)) { _ = f.offset; }          // FieldInfo { string name; usize offset; usize size; string type_name; }
for (f in @fields(Pos, Serialize)) { _ = f.attr.key; }
# }
```

## Declaring attributes

`[pub] attribute Name [for fn(..) -> R | for struct] { fields }` declares an attribute. It is also a
struct type with those fields (`r.attr.path`). Attributes are private unless `pub` and are imported like
other items (`@lib.Route(...)`, `lib.Route.Entry`).

| Kind | May tag | Collected with |
|------|---------|----------------|
| `attribute A for fn(P) -> R` | non-generic functions with exactly that signature (E0841) | `@collect(A)` → `A.Entry[]` with `attr`, `name`, `func` |
| `attribute A for struct` | non-generic structs | `@collect(A)` → `A.Entry[]` with `attr`, `name`, `size`, `align` |
| `attribute A` (plain) | struct fields (and other items) | `@fields(T, A)` |

## Using attributes

- `@Name(args)` comes before a function or struct (before `pub`), or before a struct field. Arguments
  are constant expressions (E0015), positional in field order or named `field: value`; missing fields
  are zero.
- Fields only take plain attributes; anything on the wrong kind of item is E0840. An unknown attribute
  is E0203.
- `@if(...)` must come before other attributes (`@if(c) @Route("/") Resp f(..)`).

## Built-in attributes

- `@borrow`: marks a function (taking a receiver parameter and returning a value) as returning a
  pointer or slice borrowed from its receiver. The compiler rejects storing or returning the result,
  or using it after any mutating call (other than a `@borrow` / `@view` one) or assignment on the
  receiver (E0595; [Safety checks](spec:safety-checks/pointer-lifetimes)). Use it inline or bind it with
  `if (var x = ...)`.
- `@view`: a relaxed `@borrow` for views of a whole buffer (`List.items()`, `StringBuilder.view()`):
  the result may also be kept in a local declared in the owner's block or a nested one, as long as
  the owner is a local, a parameter or a field of one. It still may not be returned or stored
  anywhere else, and every use is checked against mutations of the owner (E0595). A `@borrow` /
  `@view` function may return a borrow of its own first parameter.
- `@consumes` / `@consumes("param")`: marks a function as freeing its first parameter, or the one
  named, which must be a pointer, slice or interface (E0840, E0061 for other arguments). After a call,
  the caller's local passed there (and locals copied from it) must not be used again in the same
  block (E0589); a call inside a nested block or a `defer` is not tracked. `mem.destroy` and
  `mem.free_slice` carry it.
- `@noescape` / `@noescape("p", ...)` and `@escapes` / `@escapes("p", ...)`: pin part of the inferred
  [escape summary](spec:safety-checks/calls) of a function, for every parameter or the named ones
  (E0840 for an unknown name or a parameter pinned both ways, E0061 for non-string arguments).
  `@noescape` promises the parameter is never stored anywhere long-lived; a body that stores it is
  E0590, reported where it happens. `@escapes` makes callers treat the parameter as stored even when the
  body does not store it yet. Pin the parameters of a `pub` function so a change to its body cannot
  silently turn calls in other packages into errors.
- `@auto_pad`: attached to a `struct` (else E0840); emits C23 `alignas(8)` on `Vec2` fields,
  `alignas(16)` on `Vec3`/`Vec4`/`Mat3`/`Mat4` fields, and aligns the struct itself to 16 bytes so
  its layout and size match GPU `std140`/`std430` rules without manual `_pad` fields.

```vex
import std.collections.list;
import std.collections.list.List;

# void demo() {
mut List<int> xs = list.create<int>(ctx.allocator);
defer xs.destroy();
_ = xs.push(1);
int[] mut v = xs.items();          // `@view`: fine in a local
_ = xs.push(2);                     // may reallocate: `v` is stale now
v = xs.items();                    // re-fetch before using it again
if (int* last = xs.last()) {       // `@borrow`: only inline / `if (var ...)`
    assert_eq(*last, v[1]);
}
# }
```

## Reflection

- `@collect(A)` (`A` a `for fn` or `for struct` attribute, else E0842) is a read-only `A.Entry[]` with
  every tagged item of the whole program, in module and source order.
- `@fields(T)` lists the fields of a non-generic struct as `FieldInfo` (name, byte offset, size, type
  name); `@fields(T, A)` lists only the fields tagged with plain attribute `A`, as `A.Field` (the same plus
  `attr`).

## Schemas

`@schema(T)` describes a whole type tree: `T` and every type reachable from it through fields, array
and slice elements and enum variants. `@schema(T, A, B, ..)` also records, for every struct and
field, its use of each listed attribute. The result is a `Schema` of read-only constant tables (no
run-time work, no registration), the building block of serializers such as
`std.pack`:

```vex
attribute Skip {}

enum Shape { Circle { f32 r }, Rect { f32 w; f32 h } }
struct Vec3 { f32 x; f32 y; f32 z; }
struct Entity {
    string name;
    Vec3 pos;
    Shape shape;
    Entity[] children;
    @Skip u64 handle;
}

usize type_count<T>() {
    Schema s = @schema(T);                 // also works on type parameters
    return s.types.len;
}

# void demo() {
Schema s = @schema(Entity, Skip);
SchemaType root = s.types[0];              // always `T`
for (i in root.first..root.first + root.count) {
    SchemaField f = s.fields[i];
    SchemaType ft = s.types[f.type];
    bool skipped = f.attrs[0] != null;     // `@Skip` on this field?
    _ = ft.size;
    _ = skipped;
}
assert(s.types[s.fields[1].type].pod);     // `Vec3` is plain data
assert_eq(type_count<Vec3>(), 2 as usize); // Vec3, f32
# }
```

- `Schema { SchemaType[] types; SchemaField[] fields; SchemaVariant[] variants; }`; `types[0]` is `T`.
  Each type appears once, so recursive types (`Entity[] children`) point back to an earlier row.
- `SchemaType { u8 kind; bool pod; bool mutable; usize size; usize align; u32 elem; usize len; u32 first;
  u32 count; string name; void?[] attrs; }`: `size` and `align` are the C layout; `pod` is true when
  the value is plain bytes (no strings, slices, pointers or other references anywhere inside).
  - `elem`: element type of arrays, SIMD vectors and slices (index into `types`); `len`: array length.
  - `first` / `count`: the struct's fields (in `fields`), or the enum's variants (in `variants`).
  - `mutable`: a `mut T[]` slice or `mut T*` pointer.
- `SchemaField { string name; u32 type; usize offset; void?[] attrs; }`: `offset` is the byte offset in
  the containing struct, or in the enum value for variant fields.
- `SchemaVariant { string name; i64 discr; u32 first; u32 count; }`: the variant's value (simple enums)
  and its fields. A tagged union stores the variant's index as a `u32` at offset 0.
- `attrs` has one entry per attribute listed after `T`: a pointer to that attribute's value on the
  struct (for `types`) or field (for `fields`), or `null`. Cast it to read it: `(p as Skip*)`. `for fn`
  attributes cannot be listed (E0842); `T` must have a size (E0844).
- `kind` codes:

| Code | Kind | Code | Kind | Code | Kind |
|------|------|------|------|------|------|
| 0 | other (function pointer, interface, atomic, ...) | 7 | `u16` | 14 | `string` |
| 1 | `bool` | 8 | `u32` | 15 | fixed array or SIMD vector |
| 2 | `i8` (and `char`) | 9 | `u64` | 16 | slice |
| 3 | `i16` | 10 | `isize` | 17 | struct |
| 4 | `i32` | 11 | `usize` | 18 | simple enum (`i32`) |
| 5 | `i64` | 12 | `f32` | 19 | tagged union (including `Option<T>`) |
| 6 | `u8` | 13 | `f64` | 20 | pointer |

A `distinct` type has the kind of its base type and its own name.
