# Getting started

Vex is a procedural, data-oriented systems language with C-like syntax. It compiles to readable C23
and builds native or cross-compiled binaries without a garbage collector, classes, or exceptions.
In exchange, the compiler checks mutability, null pointers, pointer lifetimes, and data races for you.

This tutorial walks through every feature of the language in order, using small, self-contained
examples. For exact rules and edge cases, each lesson links to the matching chapter of the
[Language reference](spec:introduction).

## Installing Vex

Install the prebuilt toolchain (`vexup`, `vex`, `vmm`, `vex-lsp`, and `std`) into `~/.vex`:

```sh
# Linux & macOS
curl -fsSL https://raw.githubusercontent.com/thomasgoossen04/Vex/main/install.sh | sh

# Windows (PowerShell)
irm https://raw.githubusercontent.com/thomasgoossen04/Vex/main/install.ps1 | iex
```

Vex uses `zig cc` (downloaded automatically on first build) or a system `clang`/`gcc` to compile the
generated C. Check which C compiler Vex will use:

```sh
vex toolchain
```

You will use two commands throughout this tutorial:

- **`vex`** compiles and runs a single `.vx` file (`vex run hello.vx`, `vex check hello.vx`).
- **`vmm`** (the Vex Module Manager) manages multi-file projects, dependencies, tests, and docs.

## Hello, world

Every Vex file starts with a `module` declaration. The standard library (`std`) is always available
without extra configuration.

```vex
module main;

import std.io;

int main() {
    io.println("Hello from Vex!");
    return 0;
}
```

Save this as `hello.vx` and run it:

```sh
vex run hello.vx
```

Line by line:

- `module main;` names the module this file belongs to. There are no header files.
- `import std.io;` imports the standard console and I/O module under the name `io`.
- `int main()` is the entry point, returning an exit code (`0` means success).

## Formatted output

For printing numbers, booleans, and formatted values, import `std.fmt` and pass a slice of typed
`fmt.Arg` wrappers (`fmt.s`, `fmt.i`, `fmt.u`, `fmt.f`, `fmt.b`):

```vex
module main;

import std.fmt;

int main() {
    string lang = "Vex";
    int year = 2026;
    f64 pi = 3.14159;

    fmt.println("Welcome to {} ({})! pi ~ {:.2}", [
        fmt.s(lang),
        fmt.i(year as i64),
        fmt.f(pi),
    ]);
    return 0;
}
```

## Creating a project with `vmm`

For anything larger than a single file, create a package:

```sh
vmm new hello
cd hello
vmm run
```

This generates `vmm.toml` (the package manifest) and `src/main.vx`. You can inspect the C23 code
Vex generates at any time with `vmm emit --stdout` or `vex emit hello.vx`.

See [Introduction](spec:introduction) and [Tooling](spec:tooling) for the full CLI reference.
