---
name: build-and-test
description: How to build, test and run the Vex compiler in this repo (cargo build/clippy/test, ./test.sh, std tests, cross-compiling, the zig toolchain). Use before building or testing a change to the compiler, std or packages.
---

# Build, test, run

Requires Rust (edition 2024) and `clang` with C23 support on PATH (tests shell out to clang). `zig` (0.17.x) is optional for the tests but is the default toolchain of `vex`/`vmm`; when found, tests also check the generated C with `zig cc -Werror` and run the cross-compile tests (they skip without zig).

- `./test.sh` runs the full check suite (build, clippy, `cargo test`, std tests with zig/clang/musl/qemu, doc tests of std and every `pkgs/*` (`vmm test --doc`), std cross-compiles; `--quick` = build + clippy + compiler tests, `--fail-fast`). Steps whose tools are missing are skipped.
- `cargo build` / `cargo clippy --all-targets` (keep both warning-free).
- `cargo test` — unit + end-to-end tests in `src/tests.rs`: compile programs in memory with `driver::compile_str`, assert diagnostic codes, check generated C with `clang -std=c23 -Wall -Wextra -pedantic -Werror -fsyntax-only` (+ zig cc), build+run programs comparing stdout, cross-compile hello for linux-static / windows. Toolchain unit tests live in `src/toolchain.rs`.
- `cargo run -- build examples/hello.vx` → `./hello` and `./hello.c` in the cwd (both git-ignored).
- `cargo run -- emit file.vx` prints the C; `cargo run -- check file.vx` prints only diagnostics; `cargo run -- run file.vx`.
- Cross: `cargo run -- build examples/hello.vx --target windows -o /tmp/x/hello` (→ hello.exe), `--target linux-static`, `--target linux-arm64-static`. Run results with `wine` / `qemu-aarch64` if installed. `cargo run -- toolchain` shows the selected compiler; `--cc clang` forces clang.
- Test the zig download without touching ~/.vex: `VEX_HOME=<scratch> PATH=<dir with only curl,tar,xz,sha256sum> target/debug/vex run examples/hello.vx`.
- Diagnostics render in color only when stderr is a terminal; tests render with `render_diagnostics(false)`.
- Tests never run automatically: not on pushes, pull requests or releases. `.github/workflows/ci.yml` is a manual workflow (Actions → ci → Run workflow). Jobs: Linux x86_64 (container `ubuntu:26.04`, as clang >= 19 is needed for `#embed`: build, clippy `-D warnings`, `cargo test`, torture soak, std tests with zig / scalar math / clang / linux-static, `vmm test --no-run` for macos, macos-x64, windows, windows-arm64), Linux arm64 (same container on `ubuntu-24.04-arm`, without clippy, torture and cross-compiles) and macOS arm64 (std with zig and clang, macos-x64 under Rosetta when installed). Windows is cross-compiled only, never run. Shared setup is in `.github/actions/setup`. Run `./test.sh` (or at least `--quick`) before sending a change. `cargo fmt --check` is not enforced (the tree is not rustfmt-clean).
