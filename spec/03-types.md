# Types

Vex is statically typed. Every value has one type known at compile time; there is no implicit
truthiness and only a small set of implicit conversions.

## Primitive types

| Type | Size | Notes | In C |
|------|------|-------|------|
| `bool` | 1 | `true` / `false` | `bool` |
| `i8` `i16` `i32` `i64` | 1–8 | signed integers; `int` = `i32` | `int8_t` … `int64_t` |
| `u8` `u16` `u32` `u64` | 1–8 | unsigned integers; `uint` = `u32`, `byte` = `u8` | `uint8_t` … `uint64_t` |
| `isize` `usize` | pointer | signed / unsigned pointer-sized integers | `ptrdiff_t`, `size_t` |
| `f32` `f64` | 4, 8 | IEEE floats; `float` = `f32`, `double` = `f64` | `float`, `double` |
| `char` | 1 | C's `char`, for C interop | `char` |
| `void` | — | no value; only as a return type or behind a pointer | `void` |
| `string` | 2 words | immutable UTF-8 byte slice | `vx_string` |

## Composite types

| Type | Meaning | Chapter |
|------|---------|---------|
| `T*`, `mut T*` | non-null pointer to read-only / mutable `T` | [Mutability](spec:mutability) |
| `T?` (also `T*?`), `mut T?` | nullable pointer | [Null safety](spec:null-safety) |
| `T[N]` (also `[N]T`) | fixed-size array, a value | [Arrays, slices and strings](spec:arrays-slices-strings) |
| `T[]`, `mut T[]` | slice: pointer and length | [Arrays, slices and strings](spec:arrays-slices-strings) |
| `struct S`, `S<A>` | struct, generic struct instance | [Structs](spec:structs), [Generics](spec:generics) |
| `enum E`, `E<A>` | simple enum or tagged union | [Enums and match](spec:enums) |
| `distinct N Base` | nominal wrapper over a numeric or `bool` type | below |
| `I`, `mut I`, `I?` | interface value (fat pointer) | [Interfaces](spec:interfaces) |
| `fn(A, B) -> R` | function pointer | [Function pointers](spec:function-pointers) |
| `Arena` | built-in bump allocator | [Memory](spec:memory) |
| `atomic<T>`, `Mutex<T>`, `Job<T>` | built-in concurrency types | [Concurrency](spec:concurrency) |
| `f32x4`, `i32x4`, `u8x16`, … | built-in SIMD vector types | below |
| `var` | inferred type, for local variables only | below |

## Type inference

`var name = expr;` declares a local whose type is the type of `expr`. Only locals can be inferred:
parameters, return types, fields and globals are always written out. An expression with no type of its
own (`null`, or a call whose generic parameters cannot be inferred) cannot initialize a `var` (E0282).

```vex
# void demo() {
var n = 5;             // int
var name = "vex";      // string
mut var total = 0.5;   // f64, mutable
total += 1.0;
# }
```

## Literals and expected types

Integer and float literals have no fixed type: they take the numeric type the context expects (the
declared type, the parameter type, the other operand). Without one, an integer literal is `int` and a
float literal `f64`. A literal that does not fit the expected type is E0080.

```vex
# void demo() {
u8 small = 200;        // fine
f32 half = 0.5;        // f32, no cast needed
i64 big = 1 << 40;     // the literals are i64
# }
```

## Implicit conversions

A value converts automatically, without a cast, in these cases only:

- integer widening of the same signedness (`i8 → i32`, `u16 → u64`), and unsigned to a wider signed
  type (`u8 → i16`);
- `f32 → f64`;
- pointers: `mut T* → T*`, `T* → T?`, `null → T?`, `T* → void*`, and between `u8*`, `i8*` and `char*`;
- arrays and slices: `T[N] → T[]`, `mut T[] → T[]`;
- interfaces: `T* → I` and `mut T* → mut I` when struct `T` declares `: I`, `mut I → I`, `I → I?`,
  `null → I?`;
- function pointers: a named non-generic function → `fn(..) -> R`, `fn(..) -> R → (fn(..) -> R)?`,
  `null → (fn(..) -> R)?`.

Everything else is a type mismatch (E0308) and needs an explicit cast.

## Casts

`expr as T` converts explicitly. Allowed casts:

| From | To |
|------|----|
| any number | any number (integers truncate or wrap like C; floats round toward zero, saturating at the integer type's range, NaN → `0`) |
| `bool` | any integer (`0` / `1`) |
| integer | simple enum, and back |
| pointer | another pointer type |
| pointer | `usize` / `isize` (the address, as a plain integer) |
| `distinct` type | its base type (and back, or to any compatible primitive) |

Integer → pointer and every other combination is E0605.

```vex
# void demo(f64 x, u8* bytes) {
int whole = x as int;
u32* words = bytes as u32*;
usize addr = bytes as usize;
# }
```

## Distinct types

`[pub] distinct Name Base;` declares a new nominal type with the exact same representation, layout
and operators as `Base` (a numeric type or `bool`, or another `distinct` type; anything else or a
cycle is E0416), at zero runtime cost (`typedef` in C).

```vex
pub distinct EntityId u32;
distinct Meters f32;

bool is_valid(EntityId self) { return self != 0; }

# void demo() {
EntityId a = 1;               // untyped literals take the expected distinct type
EntityId b = a + 2;           // arithmetic and comparisons require the same distinct type
u32 raw = b as u32;           // conversions to/from the base type require `as`
EntityId back = raw as EntityId;
int[4] xs = [10, 20, 30, 40];
int v = xs[a as usize];       // indexing requires `as`
_ = back.is_valid();
_ = v;
# }
```

- Mixing a `distinct` type with its base type or with another `distinct` type is a type error
  (E0308 / E0369).
- Inherits the base type's generic bounds (`eq`, `ord`, `num`), so a `distinct` integer works as a
  `Map` key and in `sort.sort`.
- Methods may be declared on a `distinct` type in its defining module (E0593 otherwise).
- `@fields` reports the distinct type's name in `type_name`.

## SIMD vectors

Vex provides built-in fixed-width SIMD vector value types lowered directly to hardware vectors
(SSE/AVX on `x86_64`, NEON on `aarch64`, and automatically scalarized on targets without vector
instructions):

| Width | Float | Signed integer | Unsigned integer |
|-------|-------|----------------|------------------|
| 64-bit | `f32x2` | `i32x2` | `u32x2` |
| 128-bit | `f32x4`, `f64x2` | `i8x16`, `i16x8`, `i32x4`, `i64x2` | `u8x16`, `u16x8`, `u32x4`, `u64x2` |
| 256-bit | `f32x8`, `f64x4` | `i32x8`, `i64x4` | `u32x8`, `u64x4` |

- **Construction:** `f32x4(1.0, 2.0, 3.0, 4.0)`, `f32x4.zero()`, `f32x4.splat(x)`, unaligned
  `f32x4.load(ptr)` (`T*`), and bounds-checked `f32x4.load_slice(slice, offset)` (`T[]`, `usize`).
- **Operators:** lane-wise `+`, `-`, `*`, `/`, unary `-`, compound assignment (`+=`, …); `%`, `&`,
  `|`, `^`, `~`, `<<`, `>>` on integer vectors. Comparisons (`==`, `!=`, `<`, `<=`, `>`, `>=`) return
  the matching signed integer mask vector (`i32x4` for `f32x4`, `i64x2` for `f64x2`, etc.) with `-1`
  for true lanes and `0` for false lanes.
- **Lanes:** `v[i]` reads (and writes on `mut` vectors) with bounds checking; `v.len` is the lane
  count (`usize`). Taking the address of a single lane (`&v[i]`) is rejected (E0745).
- **Methods:** `v.store(mut T*)`, `v.store_slice(mut T[], usize)`, `v.min(o)`, `v.max(o)`,
  `v.abs()` (float/signed), `v.sqrt()` (float), `v.sum()`, `mask.select(t, f)`,
  `v.swizzle(i0, ...)` (constant indices in `0..N`), and `v.shuffle(o, i0, ...)` (constant indices in
  `0..2*N`).

```vex
# void demo() {
f32x4 a = f32x4(1.0, 2.0, 3.0, 4.0);
f32x4 b = f32x4.splat(2.0);
mut f32x4 c = a * b + f32x4(1.0, 0.0, 0.0, 0.0);
c[3] = 10.0;
i32x4 mask = c > f32x4.splat(4.0);
f32x4 picked = mask.select(c, f32x4.zero());
f32x4 rev = picked.swizzle(3, 2, 1, 0);
f32 total = rev.sum();
_ = total;
# }
```
