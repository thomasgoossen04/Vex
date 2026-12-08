# Modules and visibility

Every `.vx` file is one module. Modules import each other by dotted name; there are no header files and
no forward declarations, so items may be used before the line that declares them.

```vex
module game.player;                    // the first item of every file

import std.io;                         // a module: io.println(...)
import std.collections.list as lists;  // a module under another name: lists.List<int>
import std.collections.map.Map;        // one item: Map<string, int>
import std.math.vec.Vec2 as V2;        // one item under another name
import std.core.*;                     // every `pub` item of std.core

pub struct Player {
    pub int hp;
    int secret;                        // private: only code in game.player sees it
}

pub void heal(mut Player* self, int n) { self.hp += n; }
void helper() {}                       // private to the module
```

## The module line

A file starts with `module a.b.c;` (optionally preceded by doc comments). The name decides where the
file lives, and it must match the path it is imported by (E0584): `import game.player;` loads
`game/player.vx` relative to the entry file's directory. A file without a `module` line is E0202.

A word before `module` selects a [module kind](spec:module-kinds) (`clib module geom;`,
`gc module app;`). A module may be guarded by `@if(cond);` on the line after `module`
([Conditional compilation](spec:conditional-compilation/module-guards)).

## Imports

| Form | Brings into scope |
|------|-------------------|
| `import a.b;` | the module, as `b` (`b.Item`) |
| `import a.b as m;` | the module, as `m` |
| `import a.b.Item;` | the `pub` item `Item` itself |
| `import a.b.Item as X;` | the item, as `X` |
| `import a.b.*;` | every `pub` item of `a.b` |

- Imports are resolved by file: `import a.b;` loads `a/b.vx` (relative to the entry file's directory, or
  inside a package, see below). `import a.b.Item;` first looks for `a/b/Item.vx` and otherwise imports
  the item `Item` of module `a.b`. A missing file is E0583, an unknown item E0432.
- Imported items are referred to through the module's last path segment or alias: `io.println`,
  `lists.List<int>`.
- A name may be defined only once per module, whether by a declaration or an import (E0428). Importing
  an item that a glob import already provides is also E0428.
- Imports are not re-exported: `import std.io;` in module `a` does not make `io` visible to modules
  that import `a`.
- An import that the module never refers to is warning W0006. `pub import a.b;` marks an import as
  intentional (for example a package's `lib.vx` that imports every submodule so they are all compiled)
  and is never reported as unused. `pub` does not re-export the import.

## Visibility

Top-level items (functions, structs, enums, interfaces, attributes, globals, context fields) and
struct fields are **private by default**: usable only inside their own module. `pub` makes them
visible to importing modules.

```vex
struct Account { pub string owner; int balance; }

void deposit(mut Account* self, int n) { self.balance += n; }   // fine: same module
```

Using a private item from another module is E0603 (E0624 for a private method), a private field
E0451 / E0616: private fields can be read, written and initialized only inside their own module.

## Packages

Projects managed by `vmm` (see [Tooling](spec:tooling/vmm)) are **packages**: a directory with
`vmm.toml` whose modules live under `src/`. A package's dependencies are imported by package name:

- `import pkg;` loads `<pkg>/src/lib.vx` (the package's root module).
- `import pkg.sub;` loads `<pkg>/src/sub.vx`.
- Inside a package, its own name is an alias for its `src/` directory: `import mygame.player;` and
  `import player;` load the same file.

## The standard library

The package `std` is always available, in single files and in `vmm` projects alike, without declaring a
dependency: `import std.io;`. A `std` dependency in `vmm.toml` replaces the bundled one;
`[package] std = false` or `vex --no-std` turn it off (an `import std.*` is then E0583).

The compiler finds std at `$VEX_STD`, else `<vex executable dir>/../share/vex/std` (where installers put
it), else the `std/` folder of the source tree it was built from. Its modules (`std.io`, `std.fmt`,
`std.mem`, `std.collections.*`, `std.math.*`, `std.fs`, ...) are documented on this site: run
`vex docs` to open the documentation of the std that matches your compiler.

## Doc comments

Lines starting with `///` are **doc comments**: Markdown attached to the item that follows. `////` (four
or more slashes) is an ordinary comment.

```vex
/// A 2D point in world units.
///
/// ```vex
/// Point p = Point { x: 1, y: 2 };
/// ```
pub struct Point {
    /// Horizontal position.
    pub f32 x;
    /// Vertical position.
    pub f32 y;
}
```

- Doc comments document a module (before its `module` line), a `struct`, `enum`, `interface`,
  `attribute`, function or method, global, struct or attribute field, enum variant, interface method,
  context field, or a single item guarded by `@if(cond)`. At most one space after `///` is removed from
  each line.
- A doc comment that is not attached to any of these (inside a function body, before `}` or the end of
  the file, on an `import`, `@c_import`, `test`, `static_assert` or `@if { ... }` block) is warning W0003.
- `vex doc` turns them into the documentation website; `vex lsp` shows them on hover and in completions.
  In the HTML, `` `Name` `` and `[Name]` link to a documented item, `[text](spec:<chapter>)` links into this
  reference, and ```` ```vex ```` blocks are highlighted and become [doc tests](spec:testing/doc-tests).
