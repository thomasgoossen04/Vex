# Modules and packages

Vex organizes code into modules — one file per module, with no header files and no `#include`.
Packages are managed by `vmm` using a `vmm.toml` manifest.

## Module declarations and imports

Every `.vx` file begins with `module <path>;`. In a package, a module's dotted name matches its
file path under `src/` (for example, `module game.math;` lives at `src/game/math.vx`, and the
package root `module mylib;` lives at `src/lib.vx`).

Vex supports four `import` forms:

```vex ignore
module main;

import std.io;              // qualified access: io.println(...)
import std.math as m;       // aliased access:   m.sqrt(...)
import std.core.Option;     // single item:      Option<int>
import std.core.*;          // glob import:      every `pub` item in std.core
```

`import std.core.*;` is the standard idiom so `Option`, `Result`, `Status`, `some`, `none`, `ok`,
and `err` are directly in scope (fall back to `import std.core;` if a name clashes, such as
`std.collections.map` with `core.map`). For other modules, prefer qualified imports over globs.

## Visibility (`pub`)

Everything is **private to its module by default**. Mark an item `pub` to export it. For structs,
both the struct **and** each field you want callers to access must be marked `pub`:

```vex
module geometry;

/// A 2D point with public coordinates.
pub struct Point {
    /// Horizontal coordinate.
    pub f32 x;
    /// Vertical coordinate.
    pub f32 y;
    int internal_id;        // private: only readable/writable inside `geometry`
}

/// Constructs a point with a default internal id.
pub Point make_point(f32 x, f32 y) {
    return Point { x: x, y: y, internal_id: 1 };
}

void helper() {}            // private function
```

Attempting to read a private field (`E0616`) or call a private function (`E0603`) from another
module is a compile error.

## Doc comments (`///`)

Triple-slash comments (`///`) placed directly above a declaration become its documentation in
`vex docs` / `vmm doc`. They support Markdown, `` `ItemName` `` cross-links, and runnable
```` ```vex ```` doc-test blocks (tested with `vmm test --doc`).

## Packages with `vmm`

A `vmm` package has a `vmm.toml` at its root:

```toml
[package]
name = "myapp"
version = "0.1.0"

[dependencies]
# Local path dependency or Git repository:
# mathlib = { path = "../mathlib" }
```

- An **application** package has `src/main.vx` (`module main;` with `int main()`).
- A **library** package has `src/lib.vx` (`module <name>;`). Running `vmm build` on a library
  produces `target/<profile>/lib<name>.a`.
- The standard library (`std`) is always available and never listed in `[dependencies]`.

Common `vmm` commands:

```sh
vmm new myapp           # create a binary package (`--lib` for a library)
vmm check               # type-check without linking
vmm build               # compile debug binary or static library
vmm run                 # build and run
vmm test                # run unit tests
vmm doc --open          # generate and open HTML docs for the package
```

See [Modules and visibility](spec:modules) and [Tooling](spec:tooling).
