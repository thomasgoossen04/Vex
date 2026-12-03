# Conditional compilation and embedded files

Vex handles platform-specific code and compile-time asset embedding directly in the language,
without a C preprocessor.

## Conditional compilation (`@if`)

`@if(cond)` selects top-level items, item groups, or statements at compile time. Inactive branches
are parsed for syntax but never type-checked or emitted into C, so they may reference OS-specific
items or C headers.

```vex
module main;

import std.fmt;

@if(target.os == "windows") string LINE_END = "\r\n";
@if(target.os != "windows") string LINE_END = "\n";

@if(target.pointer_width == 64) {
    string ARCH_NOTE = "64-bit";
} @else {
    string ARCH_NOTE = "32-bit";
}

int main() {
    // Inside a function body, `@if` splices into the enclosing scope (no new block scope).
    @if(build.debug) {
        string mode = "debug";
    } @else {
        string mode = "release";
    }

    fmt.println("mode={}, arch={}, nl_len={}", [
        fmt.s(mode),
        fmt.s(ARCH_NOTE),
        fmt.u(LINE_END.len as u64),
    ]);
    return 0;
}
```

To guard an entire file, put `@if(cond);` immediately after the `module` line:

```vex ignore
module platform.win32;
@if(target.os == "windows");
```

### Available condition keys

| Key | Type | Example |
|-----|------|---------|
| `target.os` | `string` | `"linux"`, `"windows"`, `"macos"`, `"freebsd"`, `"wasi"` |
| `target.arch` | `string` | `"x86_64"`, `"aarch64"`, `"riscv64"`, `"wasm32"` |
| `target.abi` | `string` | `"gnu"`, `"musl"`, `"msvc"`, `"none"` |
| `target.pointer_width` | `int` | `16`, `32`, `64` |
| `build.debug`, `build.release`, `build.test` | `bool` | `build.debug && !build.test` |
| `vex.version`, `vex.major`, `vex.minor`, `vex.patch` | `string` / `int` | `vex.major >= 0` |
| `feature("name")` | `bool` | `--feature name` or `[features]` in `vmm.toml` |
| `define("NAME")` | `bool` / `string` / `int` | `-D NAME=VALUE` |

## Embedded files (`@embed` and `@embed_dir`)

`@embed("path")` bakes a file's contents directly into your binary at compile time (using C23
`#embed`). Paths are relative to the `.vx` file and cannot escape the package root (`E0851`).

```vex ignore
module assets;

// Where `string` is expected, `@embed` checks UTF-8 and gives a `string`:
pub string VERT_SHADER = @embed("../assets/basic.vert");

// Otherwise it yields a read-only `u8[]`. Optional `align:` sets alignment (power of 2, 1..4096):
pub u8[] WEIGHTS = @embed("../assets/model.bin", align: 64);

// `@embed_dir` recursively embeds every non-hidden file under a directory as `EmbedFile[]`:
pub EmbedFile[] SHADERS = @embed_dir("../assets/shaders");

pub void list_shaders() {
    for (f in SHADERS) {
        // `f.name` is the relative path with `/` separators; `f.data` is `u8[]`.
        _ = f.name;
        _ = f.data;
    }
}
```

Embedded data is immutable, lives for the entire program, and is tracked by `vmm build` so editing
an asset automatically triggers a rebuild.

See [Conditional compilation](spec:conditional-compilation) and [Embedded files](spec:embedded-files).
