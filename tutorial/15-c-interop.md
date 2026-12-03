# C interop

Because Vex compiles to C23, calling C libraries requires no FFI boilerplate or manual bindings:
import a C header directly with `@c_import`.

## Importing a C header

`@c_import("header.h") as ns;` parses the header using the toolchain's `clang` and exposes its
functions, structs, typedefs, enum constants, and `extern` variables under the namespace `ns`.

```vex
module main;

@c_import("stdio.h") as c;

int main() {
    string name = "Vex";
    // String literals convert to `const char*`.
    // For a Vex `string` value in C varargs, pass `%.*s` with `len` and `ptr`:
    _ = c.printf("Hello from %.*s via C printf!\n", name.len as int, name.ptr);
    return 0;
}
```

Key interop rules:

- **Alias required:** always write `as <alias>;` (`E0204`).
- **Pointers from C are nullable:** a C `T*` imports as `T?` (or `mut T?`), so you unwrap it with
  `if (var p = ptr)` or `??` before dereferencing.
- **Strings:** only string *literals* convert automatically to `char*`. A runtime `string` value is
  `{ ptr, len }` and cannot be passed directly to C varargs (`E0617`).
- **Object-like macros** (like `SEEK_SET` or `RAYWHITE`) work as members of the C namespace;
  function-like macros cannot be called directly (wrap them in a small C helper function if needed).

## Linking C libraries in `vmm.toml`

To use an external C library or compile local `.c` files alongside your Vex code, configure a `[c]`
section in `vmm.toml`:

```toml
[package]
name = "game"
version = "0.1.0"

[c]
include_dirs = ["vendor/raylib/include"]
lib_dirs = ["vendor/raylib/lib"]
libs = ["raylib", "m"]
sources = ["csrc/helpers.c"]
```

You can also pass `-I`, `-L`, and `-l` flags to `vex build` / `vex run` for single-file experiments.

## How Vex names look from C

If you inspect the generated C (`vex emit`) or link Vex code into a C program, Vex mangles names
predictably:

| Vex | Generated C |
|-----|-------------|
| `module game.math;` `struct Vec2` | `game_math_Vec2` |
| `fn add` in `game.math` | `game_math_add` |
| `string` | `vx_string { const uint8_t* ptr; size_t len; }` |
| `T[]` | `{ const T* ptr; size_t len; }` |
| `fn(A) -> R` | `R (*)(A)` |

To export a clean C library with an auto-generated `.h` header, use a `clib module`
([Lesson 16](tutorial:module-kinds)).

See [C interop](spec:c-interop).
