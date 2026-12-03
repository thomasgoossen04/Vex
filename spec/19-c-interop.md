# C interop

Vex calls C directly by importing C headers, and C calls Vex through the names Vex gives its items (or
through generated headers, see [clib modules](spec:module-kinds/clib-modules)).

## Importing C headers

```vex ignore
@c_import("raylib.h") as rl;

void open() {
    rl.InitWindow(800, 450, "game");            // a string literal becomes a const char*
    rl.Color c = rl.Color { r: 255, a: 255 };
    rl.ClearBackground(rl.RAYWHITE);            // object-like macro: used as is
}
```

- `@c_import("header.h") as ns;` parses the header with the C toolchain's clang and maps its functions
  (including variadic ones), structs and typedefs (with fields), enum constants and `extern` variables
  into the namespace `ns`. The alias is required (E0204); a header that cannot be parsed is E0460.
- Headers are searched in the importing file's directory, every package's source root (including
  std's), and the `-I` / `[c] include_dirs` directories. The same directories are passed to the C
  compiler, so package-private C shim headers resolve.
- A header is imported once per program; a second `@c_import` of it shares the first one's declarations.
- C types map to Vex types by size: `int` → `i32`, `long` → `i64` (`i32` on Windows), `size_t` →
  `usize`, `char*` → `char?`, and so on. Pointers from C are nullable.
- Unknown members of a C namespace (object-like macros such as `RAYWHITE`) are accepted as untyped C
  values and emitted verbatim. Function-like macros cannot be called.
- A string **literal** passed where C expects `char*` becomes a C string literal. Other `string` values
  and Vex structs cannot be passed through C varargs (E0617): pass `s.len as int, s.ptr` with `%.*s`.
- Importing headers needs clang (directly or through `zig cc`); gcc can build but not import.

## How Vex looks from C

The generated C is meant to be read and linked against.

| Vex | C |
|-----|---|
| `module game.player;` `struct Player` | `game_player_Player` |
| function `move` in `game.player` | `game_player_move` |
| global `count` in `hello` | `hello_count` |
| `main` in the entry module | `main` |
| a second method `area` (on `Rect`) in `game` | `game_Rect_area` |
| generic instance `max<int>` / `Box<f32>` | `game_max__int` / `game_Box__f32` |

| Vex type | C type |
|----------|--------|
| `int`, `u8`, … | `int32_t`, `uint8_t`, … |
| `usize`, `isize` | `size_t`, `ptrdiff_t` |
| `string` | `vx_string { const uint8_t* ptr; size_t len; }` |
| `T*` / `mut T*` / `T?` | `const T*` / `T*` / nullable pointer |
| `T[]` / `mut T[]` | `{ const T* ptr; size_t len; }` / `{ T* ptr; size_t len; }` |
| `T[N]` | a struct wrapping `T data[N]` |
| simple `enum E` | `typedef enum mod_E : int32_t` |
| `fn(A) -> R` | `R (*)(A)` |

- A Vex function (or `fn` value) passed to a C function-pointer parameter, written out or through a
  typedef, is cast to that parameter's C type. This lets `void on_event(void* data)` (`const void*` in
  C) serve as a `void (*)(void*)` callback; take `mut void*` when the callback writes through it.
- Private functions and globals are `static`. Local names that collide with C keywords get a trailing
  `_`.
- The entry point is always `int main(int argc, char** argv)`; it stores `argc` / `argv` for
  `std.os.args` before running Vex code.

## Importing C++ headers

Vex can call C++ libraries directly via `@cpp_import("header.hpp") as ns;`. Vex's own generated code stays
clean C23; only the C++ items actually referenced are bridged through an auto-generated `extern "C"` C++
shim unit compiled with `zig c++` / `clang++` and linked automatically against the C++ standard library.

```vex ignore
@cpp_import("engine.hpp") as cpp;

void run() {
    cpp.engine.math.Vec2 v = cpp.engine.math.Vec2 { x: 1.0, y: 2.0 }; // POD struct by value
    mut cpp.engine.Counter* c = cpp.engine.Counter.new(10);           // heap-allocated C++ class
    int n = c.add(5);                                                 // method + default args
    string tag = c.format_tag("ok");                                  // std::string / string_view bridge
    c.delete();                                                       // calls C++ delete
}
```

- `@cpp_import("header.hpp") as ns;` parses the header with the toolchain's C++ clang frontend (default
  `-std=c++20`; configure `[cpp]` in `vmm.toml` for `std`, `include_dirs`, `lib_dirs`, `libs`, `cxxflags`,
  `pkg_config`). The alias is required (E0204); a header that cannot be parsed is E0461.
- **Namespaces**: nested C++ namespaces are accessed with dotted paths (`ns.sub.Item`) in both types and
  expressions.
- **POD structs vs. opaque classes**: trivially copyable, non-polymorphic structs with only public
  C-compatible fields are usable by value (struct literals, field access, passing/returning by value; a
  `static_assert(sizeof(...))` verifies layout agreement). All other classes are opaque: construct them on
  the heap with `T.new(...)` (returns `mut T*`, rejected for abstract classes with E0599) and destroy them
  with `obj.delete()`, or obtain pointers from C++ factory functions (which return nullable `T?` / `mut T?`).
- **Methods, inheritance, overloads and default arguments**: instance methods (including `virtual` and
  inherited public base-class methods) and `static` methods are supported. Overloads are resolved by arity
  and argument types; omitted trailing default arguments are filled in by C++. Calling a non-`const` method
  on an immutable pointer is rejected (E0596).
- **Enums**: both unscoped `enum` and scoped `enum class` (`ns.Mode.Fast`) map to typed C++ enums that
  compare with `==`/`!=` and convert to/from integers with `as`.
- **References**: `T&` maps to `mut T*`; `const T&` maps to `T` by value for primitives, enums and POD
  structs, and to `T*` for opaque classes.
- **`std::string` and `std::string_view`**: automatically bridged to and from Vex `string` (`std::string_view`
  returns are zero-copy; by-value `std::string` returns are heap-copied).
- **Concrete template aliases**: `using Alias = Template<Args>;` / `typedef` specializations instantiated
  in the header are imported as regular structs/classes.
- **Exceptions**: every shim call catches `const std::exception&` (and `...`) at the `extern "C"` boundary
  and panics with the exception message instead of unwinding into C.
