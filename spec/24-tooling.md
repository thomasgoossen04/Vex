# Tooling

Vex ships three programs: `vex` (the compiler, documentation generator and language server), `vmm` (the
package manager and build tool) and `vexup` (the toolchain installer).

## `vex`

```text
vex check <file.vx>                  diagnostics only
vex build <file.vx> [-o exe]         build an executable (debug builds are incremental)
vex run   <file.vx> [-- args...]     build into a temporary directory and run
vex test  <file.vx> [--filter STR]   build and run the `test` blocks
vex test  --doc [dir] [--std]        build and run the doc tests of a package
vex emit  <file.vx> [-o out.c] [--standalone]   print or write the generated C23
vex artifacts <file.vx> [-o dir]     write the files custom module kinds generate (e.g. `gpu` shader bundles), no build
vex doc   [path] [--std] [--private] [--open] [--link T=HREF[=TEXT]] [-o page.html]   write the documentation page
vex docs  [path] [--std] [--private]  write it and open it in the browser
vex fmt   <files...> [--check]       format source files
vex lsp                              start the language server on stdio
vex toolchain [--cc CC] [--target T] show the selected C toolchain
vex toolchain install                download the pinned zig into ~/.vex/toolchain
vex toolchain targets                list the --target presets
```

Build options (`check`, `build`, `run`, `test`, `emit`, `artifacts`):

| Option | Meaning |
|--------|---------|
| `--release` | optimized build (`-O2`); `debug_assert` is removed, bounds checks and `assert` stay |
| `--target <T>` | cross-compile ([below](spec:tooling/c-toolchain-and-targets)); env `VEX_TARGET` |
| `--cc <CC>` | C compiler: `zig`, `clang`, `gcc` or a path; env `VEX_CC` |
| `-I <dir>`, `-L <dir>`, `-l <lib>` | C include directory, library directory, library to link |
| `--cflag <flag>` | extra C compiler flag (repeatable) |
| `--feature <NAME>` | enable `@if(feature("NAME"))` |
| `-D NAME[=VALUE]` | define for `@if(define("NAME"))` (not passed to C) |
| `--no-std` | do not make the standard library available |
| `-q`, `--quiet` | suppress status and progress output |
| `-v`, `--verbose` | show detailed build steps and underlying compiler commands |
| `--timings` | print a per-phase timing breakdown when the command finishes |

## Documentation

`vex doc` generates one self-contained HTML page (it works offline, straight from disk) from the
[doc comments](spec:modules/doc-comments) of a package, together with this language reference:

- `vex doc` documents the `vmm` package in the current directory (into `target/doc/<name>.html`), or the
  standard library when there is none; `vex doc <dir>` a package, `vex doc <file.vx>` a single file,
  `vex doc --std` the standard library (into `~/.vex/doc/std-<version>.html`).
- `vex docs` does the same and opens the page in the browser: `$BROWSER` if set, else the system default.
- `--private` also documents non-`pub` items; `-o` chooses the output file; `--link TITLE=HREF[=SUMMARY]` (repeatable) adds a link to a
  related page (another package's page, an interactive demo) in the sidebar and on the home page.
- The page has a module tree, a search box (`/` or `Ctrl+K`), source views, and documents every
  `@if` branch with its condition.

## `vmm`

`vmm` builds packages: directories with a `vmm.toml` manifest and modules under `src/`.

```text
vmm new <name> [--lib]     create a package in a new directory (binary, or library with --lib)
vmm init [dir] [--lib]     create vmm.toml in an existing directory (default: the current one)
vmm build [--release]      build target/<profile>/<name> (or lib<name>.a for a library)
vmm run [--release] [-- args...]
vmm test [filter] [--release] [--no-run] [--doc]
vmm check                  diagnostics only
vmm emit [--release] [--stdout] [--standalone]
vmm doc [--private] [--open] [-o page.html]
vmm add <name> (--path P | --git URL [--tag T | --branch B | --rev R])
vmm update                 fetch git dependencies again and update vmm.lock
vmm clean                  remove target/
vmm lsp                    start the language server
```

The build commands take `--target`, `--cc`, `--features a,b`, `--no-default-features`, `-D`, and the global feedback flags `-q`/`--quiet`, `-v`/`--verbose`, and `--timings`.

```toml
[package]
name = "game"
version = "0.1.0"
entry = "src/main.vx"     # optional: default src/main.vx, else src/lib.vx
std = true                # optional: false turns the implicit std off
vex = ">=0.1.38"          # optional: required compiler version
toolchain = "0.1.38"      # optional: the toolchain vexup selects in this directory

[dependencies]
physics = { path = "../physics" }
ui = { git = "https://example.com/ui.git", tag = "v1.2.0" }

[c]
include_dirs = ["vendor/include"]
lib_dirs = ["vendor/lib"]
libs = ["raylib"]
cflags = ["-DGAME"]
pkg_config = ["sdl3"]

[cpp]
std = "c++20"
include_dirs = ["vendor/slang/include"]
lib_dirs = ["vendor/slang/lib"]
libs = ["slang"]
cxxflags = ["-DFOO"]
pkg_config = []

[features]
default = ["audio"]
audio = []
profiler = ["audio"]

[module_kinds]
shader = { path = "../shader-kind" }

[[runtime_libs]]
name = "libMoltenVK.dylib"
os = "macos"              # optional: only for this target OS (macos, linux, windows)
search = ["$VULKAN_SDK/lib", "/opt/homebrew/lib", "vendor/lib"]
required = false          # optional: true fails the build when it is not found
```

- **Dependencies**: `path` dependencies, and `git` dependencies (with at most one of `tag`, `branch` or
  `rev`) cached under `~/.vmm/cache/git/` and pinned in `vmm.lock`. `import physics;` loads the
  dependency's `src/lib.vx` ([Packages](spec:modules/packages)).
- **Builds** go to `target/debug` or `target/release` (`target/<triple>/...` when cross-compiling). They
  are cached by content: nothing is rebuilt when the generated C, the toolchain, the flags and the
  embedded files are unchanged. Builds maintain `target/compile_commands.json` for C tools.
- **Libraries**: a package with `src/lib.vx` and no `src/main.vx` builds the static library
  `target/<profile>/lib<name>.a` (`vmm run` refuses it).
- **UI icons**: opt into the bundled component library with `vex_packages = ["uic"]`.
  Import `uic.icons.LucideIcon` for the full [Lucide](https://lucide.dev/icons/) catalog and pass
  variants such as `LucideIcon.Rocket` to `uic.icon`, `uic.icon_muted` or `uic.icon_styled`.
  Convert SVG names to PascalCase, keeping underscores between adjacent number groups
  (`arrow-down-0-1` becomes `ArrowDown0_1`).
- **Tests**: `vmm test` compiles every module under `src/` and `tests/` and runs all `test` blocks;
  `--no-run` only builds the runner (works for any target); `--doc` runs the
  [doc tests](spec:testing/doc-tests) instead.
- **Features** are build-wide: the `[features]` of all packages are merged, `default` lists the ones on
  by default, and an unknown feature name is an error.
- **`[c]`** and **`[cpp]`** settings of all packages are merged; `pkg_config` entries run
  `pkg-config --cflags --libs`. When `@cpp_import` is used, the C++ shim is compiled with `zig c++` /
  `clang++` (default `-std=c++20`) and the final binary is linked with the C++ standard library.
- **`[[runtime_libs]]`** lists shared libraries the program loads at runtime (with `dlopen`). For each
  entry that applies to the build target, `vmm build`, `run` and `test` copy the first file found in
  `search` next to the executable, so the program runs on machines without that library installed.
  Search entries are relative to the declaring manifest; a leading `$VAR` expands an environment
  variable (the entry is skipped when it is unset). On macOS a library without code for the target
  architecture is skipped. Entries come from the package, its dependencies and bundled packages: the
  `gpu` package bundles MoltenVK for its Vulkan backend on macOS when it is installed. A library that
  is not found is skipped (shown with `--verbose`) unless `required = true`.

## Incremental builds

Debug builds (`vex build` / `vex run` without `--release`, `vmm build` / `vmm run`) compile one C file per
module and recompile only what changed: editing a function body recompiles one unit, changing a public
signature or a type recompiles them all. Units compile in parallel and linking is skipped when nothing
changed. Release and test builds compile one translation unit for the best optimization. Build
directories are `$VEX_HOME/cache/build/<name>-<hash>/` for `vex` and `target/<profile>/build/` for `vmm`.
Single-unit builds of a program (release, test, `vex emit`) leave out functions, globals and interface
glue that cannot be reached from `main` (or the tests), so the C only contains the parts of `std` and other
modules the program uses. Libraries (no `main`) and modules of a custom kind keep everything; to call a Vex
function from C code by name, put it in a `clib module`.
Imported C and C++ headers are parsed in parallel and cached until the header file changes, under
`$VEX_HOME/cache/c_headers/` for `vex` (and module kind emitters) and `target/cache/c_headers/` for `vmm`.

## C toolchain and targets

Generated C is compiled, and `@c_import` headers are parsed, by one selected C toolchain.

- **Selection**: `--cc zig|clang|gcc|<path>` (env `VEX_CC`). The default is zig (the managed copy in
  `~/.vex/toolchain/`, one bundled next to `vex`, or `zig` on `PATH`), else `clang`, else `gcc`. If none
  is found, `vex` and `vmm` download the pinned zig release (checksum-verified). `VEX_HOME` overrides
  `~/.vex`. The language server never downloads.
- gcc can build but cannot import C headers.
- Debug builds use `-std=c23 -Wall -g -O0`, release builds `-O2 -DNDEBUG`. Linux builds link `-pthread`
  (and `-lm` with clang or gcc).
- **Targets**: `--target <preset|triple>` (env `VEX_TARGET`), native by default. Cross-compiling needs
  zig; any zig triple works (`riscv64-linux-musl`, `x86_64-linux-gnu.2.17`). `vex run`, `vex test`,
  `vmm run` and `vmm test` refuse targets the host cannot run.

| Preset | Triple | Notes |
|--------|--------|-------|
| `linux` | `<host-arch>-linux-gnu.2.28` | dynamic glibc ≥ 2.28: runs on nearly every distribution |
| `linux-static` | `<host-arch>-linux-musl` | fully static, no runtime dependencies |
| `linux-x64[-static]`, `linux-arm64[-static]` | `x86_64` / `aarch64` variants | |
| `windows`, `windows-arm64` | `x86_64` / `aarch64-windows-gnu` | writes `<name>.exe` |
| `macos`, `macos-x64` | `aarch64` / `x86_64-macos` | system frameworks need an SDK |

- C libraries (`-l`, `[c] libs`, `pkg_config`) are looked up on the host; for cross targets provide them
  with `-L` / `[c] lib_dirs` (`pkg-config` results are host-only).

## `vexup`

Compiler versions are `<major>.<minor>.<patch>`, where the patch number counts commits
(`vex 0.1.38 (a49877a 2026-11-21)`). `vexup` installs and switches versions:

```text
vexup [status]                       active and installed toolchains
vexup update [--keep-old] [--with-zig]   install latest and remove older versions (unless `--keep-old`)
vexup install [ver|latest] [--no-default] [--with-zig]
vexup default [ver]                  set or print the default toolchain
vexup list [--remote]                installed or available versions
vexup override set <ver> | unset | show    pin the current directory (.vex-version)
vexup link <name> [path] [--default]       use a local build as a toolchain
vexup uninstall <ver>
vexup which [vex|vmm|std]            path inside the active toolchain
vexup run <ver> <cmd...>             run vex / vmm of a specific version (or `vex +<ver> ...`)
vexup self install-shims | uninstall --yes
```

`~/.vex/bin/vex`, `vmm` and `vex-lsp` pick the toolchain from, in order: a leading `+<version>`
argument, `VEXUP_TOOLCHAIN`, a `.vex-version` file or `vmm.toml` `toolchain` in the current or a parent
directory, then `~/.vex/default`.

## Language server

`vex lsp` (or `vmm lsp`) serves editors over the Language Server Protocol: diagnostics while typing,
hover with doc comments, go to definition, find references, completion (members, modules, C headers, and
auto-import of public items from other modules with a matching quick fix), signature help, document and
workspace symbols, rename, formatting, and run buttons on `main` and `test`. Inactive `@if` code is
shown greyed out. Configurations for VS Code and Neovim are in `editors/`.
