# Introduction

Vex is a procedural, data-oriented systems language for games and engines. A Vex program compiles to
clean, readable C23, which a C toolchain (`zig cc` by default, or `clang` / `gcc`) turns into a native
or cross-compiled binary.

```vex
module hello;

import std.io;

int main() {
    io.println("Hello from Vex!");
    return 0;
}
```

## Design goals

- **C-like and procedural.** Brace syntax, functions and structs. There are no classes, no
  inheritance and no exceptions. Data is plain structs, behaviour is functions.
- **Safe where it is cheap.** Bindings are immutable unless marked `mut`, pointers are non-null unless
  marked `?`, slices are bounds-checked, and a static analyzer rejects pointers that would outlive the
  memory they point to. There is no borrow checker.
- **Memory you control.** No garbage collector by default: allocators, arenas and generational pools
  are part of the language and the standard library. Code that wants a collector opts in per module
  (`gc module`, see [Module kinds](spec:module-kinds)).
- **Readable output.** The generated C uses stable, predictable names and modern C23 features
  (`bool`, `nullptr`, `{}` initialization, `#embed`), so it can be read, debugged and linked from C.
- **Direct C interop.** C headers are imported as namespaces (`@c_import`), and Vex modules can be
  exported to C with generated headers.
- **Errors are values.** Failures are `Option`, `Result` or `Status` values, passed up with `try` and
  handled with `catch` ([Error handling](spec:error-handling)); there are no exceptions.

The ideas behind these goals, and how code written in their spirit looks, are collected in
[Idiomatic Vex](spec:idiomatic-vex).

## How to read this reference

Each chapter describes one part of the language: the syntax, the rules the compiler enforces, and the
error codes it reports when a rule is broken ([Diagnostics](spec:diagnostics) lists them all).
Examples are complete enough to compile; the test suite checks every one of them.

- *Implementation notes* about the generated C appear only where they matter to users (for example,
  how names look to C code). Everything else about the compiler's internals is documented with the
  compiler sources, not here.
- The [standard library](spec:modules/the-standard-library) is documented by `vex docs`, next to this
  reference.
