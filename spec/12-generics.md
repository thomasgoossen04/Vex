# Generics

Functions, structs and enums can take type parameters. Generic code is checked once at its definition
and compiled separately for every combination of type arguments it is used with (monomorphization),
so it costs nothing at run time.

```vex
interface Shape {
    f32 area(self);
}

struct Circle : Shape { pub f32 r; }

f32 area(Circle* self) {
    return 3.14 * self.r * self.r;
}

f32 total<T: Shape>(T[] xs) {
    mut f32 s = 0;
    for (x in xs) { s += x.area(); }
    return s;
}

T pick<T>(bool first, T a, T b) {
    if (first) {
        return a;
    }
    return b;
}

struct Stack<T> {
    T[8] items;
    usize len;
}

void push<T>(mut Stack<T>* self, T v) {
    self.items[self.len] = v;
    self.len += 1;
}

enum Maybe<T> { Just { T v }, Nothing }

# void demo() {
Circle[2] circles = [Circle { r: 1 }, Circle { r: 2 }];
f32 t = total(circles);              // T = Circle, inferred
i64 p = pick<i64>(true, 5, 9);       // explicit type argument
mut Stack<int> st = Stack<int> {};
st.push(1);                          // T = int, from the receiver
Maybe<int> m = Maybe.Nothing;        // T from the expected type
# }
```

## Type parameters and bounds

- `<T, U: I1 + I2>` after the name declares type parameters; the bounds after `:` are interfaces or
  the built-in operator bounds below. A parameter declared twice is E0403.
- Inside a generic body a `T` value can be stored, copied, passed, returned and have its address taken.
  Methods can be called only when a bound declares them (E0599), operators only with an operator bound
  (E0369).
- Methods of generic structs are generic functions whose `self` names the struct with its parameters
  (`mut Stack<T>* self`).

### Operator bounds

| Bound | Allows on `T` | Satisfied by |
|-------|---------------|--------------|
| `eq`  | `==` `!=` | numbers, `bool`, `char`, `string`, simple enums, plain structs (all fields `eq`), pointers |
| `ord` | `eq` plus `<` `<=` `>` `>=` | integers, floats, `char` |
| `num` | `ord` plus `+ - * / %`, unary `-`, `+= -= *= /= %=`, the literals `0` and `1` | integers, floats |

```vex
T max<T: ord>(T a, T b) {
    if (a > b) {
        return a;
    }
    return b;
}

T sum<T: num>(T[] xs) {
    mut T total = 0;
    for (x in xs) { total += x; }
    return total;
}

bool contains<T: eq>(T[] xs, T needle) {
    for (x in xs) {
        if (x == needle) {
            return true;
        }
    }
    return false;
}
```

The rules are strict: both operands must be the same type parameter (`a + b` with `a: T, b: int` is
E0369), there are no bitwise operators, and the only literals that adapt to `T` are `0` and `1`
(anything else is E0308). Structs never satisfy operator bounds. The names `eq`, `ord`, `num` and
`plain` are reserved: no interface may use them.

### The `plain` bound

`T: plain` accepts only types whose values are plain bytes: integers, floats, `char`, SIMD vectors,
`distinct` types of those, and arrays and (non-empty) structs whose fields are all `plain`. Every byte
pattern is a valid value of such a type and it holds no pointer, so code may view it as bytes or
reinterpret it (`std.mem.cast_slice<T: plain, U: plain>`). `bool`, enums, pointers, slices and strings
are not `plain`. A parameter with an `ord` or `num` bound is `plain` too. `plain` allows no operators
and combines with other bounds (`<T: plain + eq>`).

```vex
import std.mem;

struct Rgb { u8 r; u8 g; u8 b; }

usize byte_len<T: plain>(T[] xs) {
    return mem.cast_slice<T, u8>(xs).len;
}

void demo(Rgb[] pixels) {
    _ = byte_len(pixels);
}
```

A type argument that does not satisfy a bound is E0830. A struct satisfies interface `I` by declaring
`: I`; the interface type `I` itself also satisfies `I`; a type parameter satisfies the bounds it
declares (`num` implies `ord` implies `eq`).

## Type arguments

Type arguments are written explicitly (`pick<int>(...)`, `Stack<int>`) or inferred. For a call of a
generic function, the sources apply in this order:

1. explicit type arguments,
2. the method receiver,
3. arguments that are not literals,
4. the expected type of the call (the enclosing function's return type for `return f(...)`, a declared
   variable type, a parameter type, ...),
5. literal arguments.

A parameter fixed by an earlier source is never overridden by a later one; the argument is converted
instead. Struct and variant literals infer their parameters from the field values or the expected type.

```vex
import std.core.*;

Option<i64> big() { return some(5); }        // T = i64: the return type beats the literal
Option<int> nothing() { return none(); }     // T only appears in the return type
```

A parameter that cannot be inferred is E0282, a wrong number of type arguments E0107.

## Instances

- Each distinct combination of type arguments becomes its own function, struct or enum in the output.
  Instantiation that keeps producing bigger types without end (recursion through `Box<Box<T>>` ...) is
  E0834.
- Methods reached through a bound may be private to another module.
- A generic function cannot be used as a function pointer (E0843).
