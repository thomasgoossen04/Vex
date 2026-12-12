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
vex docs  list [pkg|spec|guides|tutorial] [--private]          list packages, modules, spec, guides, or tutorial
vex docs  search <query> [--pkg P] [--kind K] [--limit N]      search std, packages, project deps, spec, and guides
vex docs  show <path> [--private]                              print full docs for a module, item, member, spec, or guide
vex fmt   <files...> [--check]       format source files
vex lsp                              start the language server on stdio
vex toolchain [--cc CC] [--target T] show the selected C toolchain
vex toolchain install                download the pinned zig into ~/.vex/toolchain
vex toolchain targets                list the --target presets
```

Build options (`check`, `build`, `run`, `test`, `emit`, `artifacts`):

| Option | Meaning |
|--------|---------|
| `--release` | optimized build; `debug_assert` is removed, bounds checks and `assert` stay |
| `--optimize <MODE>` | what a release build optimizes for: `balanced` (default), `speed`, `size` or `build_time` ([below](spec:tooling/release-builds)) |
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
- For terminal and AI-agent workflows, `vex docs` (and `vex doc`) also supports plain-text queries across `std`,
  bundled packages, the current `vmm` project and its dependencies, plus the embedded specification, guides, and tutorial:
  - `vex docs list [scope]` lists packages and documentation sections, or the modules/chapters inside one (`std`, `gpu`, `spec`, `guides`, `tutorial`).
  - `vex docs search <query> [--pkg PKG] [--kind KIND] [--limit N] [--private]` searches modules, items, methods, enum variants, spec chapters, guides, and tutorial lessons.
  - `vex docs show <path> [--private]` prints signatures, members, and doc comments for a module, item, member, or embedded page (`spec:<slug>[/<section>]`, `guide:<pkg>[/<lesson>[/<section>]]`, `tutorial:<slug>[/<section>]`).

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
vmm ai-setup [--agent all|agents|claude] [--global] [--no-instructions]   install writing-vex and building-vex-desktop-apps with agent pointers
vmm lsp                    start the language server
```

`vmm ai-setup` installs both skills and their references in each selected layout. The project pointers
direct desktop GUI tasks to the desktop skill. Its visual defaults apply only without user or project
UI direction. Pass `--no-instructions` to skip the pointers. Global installs also skip them.
Rerun the command after upgrading vmm to refresh installed copies.

The build commands take `--target`, `--cc`, `--optimize`, `--features a,b`, `--no-default-features`, `-D`, and the global feedback flags `-q`/`--quiet`, `-v`/`--verbose`, and `--timings`.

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
sources = ["native/bridge.cpp", "vendor/lib/src/*.cpp"]   # compiled into the program
link_file = "native/build/link.flags"                     # extra linker arguments, one per line

[features]
default = ["audio"]
audio = []
profiler = ["audio"]

[feature.audio.cpp]       # [c] / [cpp] settings used only while `audio` is enabled
sources = ["native/audio.cpp"]

[module_kinds]
shader = { path = "../shader-kind" }

[release]
optimize = "balanced"     # optional: "balanced" (default), "speed", "size" or "build_time"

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
  by default, and an unknown feature name is an error. A project's `default` may name a feature declared
  by a dependency, which is how an optional part of a package is switched on. `[feature.<name>.c]` and
  `[feature.<name>.cpp]` tables hold native settings that apply only while the feature is enabled.
- **`[c]`** and **`[cpp]`** settings of all packages are merged; `pkg_config` entries run
  `pkg-config --cflags --libs`. When `@cpp_import` is used, the C++ shim is compiled with `zig c++` /
  `clang++` (default `-std=c++20`) and the final binary is linked with the C++ standard library.
- **`[cpp] sources`** are compiled by the C++ compiler (`.c` files by the C compiler) without warnings,
  optimized, cached per target and profile, and linked into the program. `dir/*.cpp` takes a directory.
- **`[cpp] link_file`** names a file of extra linker arguments, typically written by a `[[pre_build]]`
  script: lines starting with `-` are passed to the linker, others are library files relative to the
  manifest. Hooks receive the target in `VMM_TARGET` (empty for a native build), `VMM_TARGET_OS` and
  `VMM_TARGET_ARCH`.
- **`[release]`** `optimize` picks what release builds optimize for ([Release builds](spec:tooling/release-builds));
  `--optimize` overrides it. Only the built package's setting applies, not its dependencies'.
- **`[[runtime_libs]]`** lists shared libraries the program loads at runtime (with `dlopen`). For each
  entry that applies to the build target, `vmm build`, `run` and `test` copy the first file found in
  `search` next to the executable, so the program runs on machines without that library installed.
  Search entries are relative to the declaring manifest; a leading `$VAR` expands an environment
  variable (the entry is skipped when it is unset). On macOS a library without code for the target
  architecture is skipped. Entries come from the package, its dependencies and bundled packages: the
  `gpu` package bundles MoltenVK for its Vulkan backend on macOS when it is installed. A library that
  is not found is skipped (shown with `--verbose`) unless `required = true`.

## Incremental builds

Debug builds (`vex build` / `vex run` without `--release`, `vmm build` / `vmm run`) and release builds
(except `--optimize speed`) compile one C file per module and recompile only what changed: editing a
function body recompiles one unit, changing a public signature or a type recompiles them all. Units compile
in parallel and linking is skipped when nothing changed. Test builds and `speed` release builds compile one
translation unit. Build directories are `$VEX_HOME/cache/build/<name>-<hash>/` for `vex` (one per profile)
and `target/<profile>/build/` for `vmm`.
Release and single-unit builds of a program (test, `vex emit`) leave out functions, globals and interface
glue that cannot be reached from `main` (or the tests), so the C only contains the parts of `std` and other
modules the program uses. Libraries (no `main`) and modules of a custom kind keep everything; to call a Vex
function from C code by name, put it in a `clib module`.
Imported C and C++ headers are parsed in parallel and cached until the header file changes, under
`$VEX_HOME/cache/c_headers/` for `vex` (and module kind emitters) and `target/cache/c_headers/` for `vmm`.

## Release builds

`--release` builds optimize for one of four priorities, set with `[release] optimize` in `vmm.toml` or
`--optimize <MODE>`:

| Mode | Build | Trade-off |
|------|-------|-----------|
| `balanced` (default) | one unit per module at `-O2`, in parallel, with ThinLTO | close to `speed` at run time, a much faster build |
| `speed` | the whole program as one translation unit at `-O3` | the most cross-module optimization, the slowest build |
| `size` | units at `-Os` with LTO; the linker drops unused functions and data | the smallest executable, a little slower |
| `build_time` | units at `-O1` without LTO | the fastest optimized build; calls between modules are not inlined |

Link-time optimization (LTO) is used when the toolchain can link LTO objects for the target (checked once
per toolchain and cached in `$VEX_HOME/cache/probes/`): zig for Linux and WebAssembly targets, and clang
or gcc with an LTO-capable linker. Elsewhere, such as zig builds for Windows and macOS, `balanced` and
`size` build without it. `--cflag` and `[c] cflags` come after these flags, so they can override them.

## C toolchain and targets

Generated C is compiled, and `@c_import` headers are parsed, by one selected C toolchain.

- **Selection**: `--cc zig|clang|gcc|<path>` (env `VEX_CC`). The default is zig (the managed copy in
  `~/.vex/toolchain/`, one bundled next to `vex`, or `zig` on `PATH`), else `clang`, else `gcc`. If none
  is found, `vex` and `vmm` download the pinned zig release (checksum-verified). `VEX_HOME` overrides
  `~/.vex`. The language server never downloads.
- The Vex installers and `vexup install` / `vexup update` install the pinned Zig release by default.
  Skip that step with `--no-zig` (PowerShell `-NoZig`). This option applies only to installation.
- With `CI=true` or `CI=1`, builds download missing Zig before trying system compilers, including
  when using a release archive directly. Use `--cc clang` or `VEX_CC=gcc` to select a system compiler
  explicitly. Standard library code using C23 `#embed` needs clang 19+ or gcc 15+.
- gcc has no way to dump a header's declarations, so with gcc, `@c_import` and `@cpp_import` headers are
  parsed by `clang` (when on `PATH`) or zig, and gcc compiles and links. Without either, gcc builds
  cannot import headers, which includes the standard library.
- Debug builds use `-std=c23 -Wall -g -O0`, release builds `-DNDEBUG` plus the flags of their
  [optimize mode](spec:tooling/release-builds). Linux builds link `-pthread`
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
vexup update [--keep-old] [--no-zig]   install latest and remove older versions (unless `--keep-old`)
vexup install [ver|latest] [--no-default] [--no-zig]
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
