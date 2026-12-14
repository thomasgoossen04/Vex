# C toolchain & cross-compilation (src/toolchain.rs)

Decided 2026-11-20: Vex builds generated C with `zig cc` by default instead of requiring system clang, for a dependency-free install and cross-compilation. Embedding libclang/LLVM (huge, still needs libc/linker per target) and TCC (weak C23, no AST dump) were rejected.

- `Toolchain { kind: Zig|Clang|Gcc, program, target: Option<triple> }`. `Toolchain::select(cc, target, install)`: explicit `--cc`/`VEX_CC`, else managed zig (`~/.vex/toolchain/zig-0.17.1/`, `VEX_HOME` overrides) → zig bundled next to the binary (`<bin>/zig/zig`, `<bin>/../lib/vex/zig/zig`) → zig on PATH → clang → gcc → download zig (CLI only; the LSP uses `detect_default()` and never downloads).
- When downloads are enabled and `CI=true` or `CI=1`, an unspecified compiler behaves like `--cc zig`
  so unpacked releases avoid system compilers lacking C23 `#embed`. Explicit compiler choices still win.
- Zig download is pinned (`ZIG_VERSION` + per-host sha256 in `ZIG_RELEASES`); bumping zig means updating both from https://ziglang.org/download/index.json.
- Targets: presets in `PRESETS` (`linux` = host-arch glibc 2.28 dynamic, `linux-static` = musl, windows, macos, arm64 variants) or any zig triple. Cross targets require zig. `CompileConfig.toolchain` / `ResolvedProject.toolchain` carry it; header import uses the same `-target`; caches (header cache key, vmm build fingerprint, `target/<triple>/` dirs) include it.
- `long` width: `CHeader.long_32` is set for Windows targets so C `long` maps to i32/u32.
- System libraries (`system_libs`): Windows targets link `crypt32` in addition to the base libs so `std.tls.system_roots_pem` (`vx_tls_windows_roots`) can read the Windows `ROOT` certificate store.

Gotchas:
- `zig cc -fsyntax-only` always exits 1 with `failed to rename ... .o` (it tries to cache a nonexistent object). `dump_ast` ignores that line; tests compile with `-c -o x.o` instead of `-fsyntax-only`.
- zig cc enables trapping UBSan in debug builds; `compile` passes `-fno-sanitize=undefined` so debug behaviour matches clang/gcc. (Possible future: opt-in `--sanitize`.)
- zig 0.17.1 bundles clang 22 (system clang may be newer); emitted C must stay clean under both.
- gcc has no JSON AST dump: `dump_ast` / `dump_cpp_ast` of a gcc toolchain go through `Toolchain::header_parser` (`clang` on PATH, which reads the same system headers as native gcc, else zig; memoized per process), while gcc still compiles and links. Header caches stay keyed by the gcc toolchain's `cache_tag`.
- Native libs (`-l`, `[c] libs`, pkg-config) are host libraries; for cross targets the user must supply target libs via `-L`. Future work: vmm building C deps from source per target with zig cc, and a `[build] target` key in vmm.toml.
- Defined behaviour (`safety_flags`, part of `base_flags`, so every C compile gets them): `-fwrapv` (signed overflow wraps, as the spec says), `-fno-strict-aliasing` (pointer casts between types may alias) and, on Linux targets, `-fstack-clash-protection` (big frames probe each page; Windows probes by default, macOS/wasm reject the flag). Division, remainder and shift counts are made defined by the emitter (`vx_div_*` / `vx_rem_*` prelude helpers, masked shift counts, saturating float → integer casts through `vx_f2i_*`; constant initializers keep a plain C cast), not by flags. Measured 2026-12-10 (sort, hashing, sha256, zlib, integer loops with a variable divisor; `--optimize speed` and `balanced`): no difference beyond noise (<1%).
- `Toolchain::build_incremental` compiles split C per unit (`-c -MMD`, parallel, content-hashed objects) and links; `base_flags` holds the flags shared with `compile`. `target_parts` / `pointer_width` give `@if(target.*)` its values. zig cc supports `-MMD -MF`.
- `Toolchain::compile_static_lib` builds `.a` archives (passing `-fPIC` on non-Windows/non-wasm so archives like BearSSL can also link into shared libraries); `Toolchain::compile_shared_lib` builds `.so` / `.dylib` / `.dll` (`-shared` / `-dynamiclib`, `-fPIC` on Unix) for `vmm build --shared`, `vex build --shared`, `[package] lib_kind = "shared"`, and `py module` libraries.

- Gotcha: for Mach-O targets (`--target macos`) `zig cc -fsyntax-only` still creates an empty output file, `a.out` in the cwd by default. `Toolchain::dump_ast` therefore passes `-o <temp file>` for zig and deletes it afterwards.
