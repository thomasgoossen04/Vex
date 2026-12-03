# Attributes and reflection

Vex lets you define custom compile-time **attributes**, attach them to functions, structs, or
fields, and inspect them with `@collect` and `@fields`. Everything resolves into plain constant
tables at compile time — no runtime reflection and no manual registration boilerplate.

## Declaring and collecting function attributes

An `attribute Name for fn(Params) -> Ret { ... }` can tag any non-generic function with that exact
signature. `@collect(Name)` returns a read-only slice of `Name.Entry` covering every tagged
function in the program:

```vex
module main;

import std.fmt;

attribute Command for fn(int) -> int {
    string name;
}

@Command("double")
int cmd_double(int x) { return x * 2; }

@Command(name: "square")
int cmd_square(int x) { return x * x; }

int main() {
    for (entry in @collect(Command)) {
        int out = entry.func(5);
        fmt.println("{}(5) = {} (fn {})", [
            fmt.s(entry.attr.name),
            fmt.i(out as i64),
            fmt.s(entry.name),
        ]);
    }
    return 0;
}
```

Attribute arguments must be constant expressions and can be passed positionally or by field name
(`name: "square"`). Missing fields default to zero.

## Struct attributes and `@fields` reflection

- `attribute Name for struct { ... }` tags structs; `@collect(Name)` yields entries with `attr`,
  `name`, `size`, and `align`.
- A plain `attribute Name { ... }` (without `for`) tags struct fields; `@fields(Struct)` lists
  every field (`name`, `offset`, `size`, `type_name`), and `@fields(Struct, Attr)` lists only the
  fields carrying `Attr` (with `f.attr`):

```vex
module main;

import std.fmt;

attribute Component for struct { string tag; }
attribute Save { string key; }

@Component("position")
struct Pos {
    @Save("px") f32 x;
    @Save("py") f32 y;
    int cached_hash;
}

int main() {
    for (c in @collect(Component)) {
        fmt.println("component {} ({} bytes, align {})", [
            fmt.s(c.attr.tag),
            fmt.u(c.size as u64),
            fmt.u(c.align as u64),
        ]);
    }

    for (f in @fields(Pos, Save)) {
        fmt.println("save field {} as \"{}\" (offset {}, type {})", [
            fmt.s(f.name),
            fmt.s(f.attr.key),
            fmt.u(f.offset as u64),
            fmt.s(f.type_name),
        ]);
    }
    return 0;
}
```

## Built-in `@borrow`

Vex also provides the built-in `@borrow` attribute for methods whose return value borrows from
`self` (such as `Pool.get`). The compiler prevents callers from storing or returning the borrowed
pointer, or using it after mutating the receiver (`E0595`).

See [Attributes and reflection](spec:attributes).
