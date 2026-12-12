# Versioning, releases & `vexup` (`build.rs`, `src/version.rs`, `src/vexup.rs`)

Releases are made by the manual `release` workflow; `vexup` (a `rustup`-style version manager and
multicall shim in `~/.vex`) installs released toolchains side by side.

## Version (`build.rs`, `src/version.rs`)
- The version is `Cargo.toml`'s `version`, or `$VEX_RELEASE_VERSION` when set (a leading `v` is dropped).
- `scripts/bump-version.sh X.Y.Z` writes it into `Cargo.toml`, `Cargo.lock`, `std/vmm.toml` and
  `editors/vscode/package.json`; a release is that commit plus the tag `vX.Y.Z`.
- `build.rs` exports `VEX_VERSION` (`0.2.0`), `VEX_VERSION_MAJOR/MINOR/PATCH`, `VEX_COMMIT` (`3915bca` / `-dirty`),
  `VEX_COMMIT_DATE` (`YYYY-MM-DD`), and `VEX_VERSION_LONG` (`0.2.0 (3915bca 2026-12-03)`).
- `@if` supports `vex.version` (string) and `vex.major`, `vex.minor`, `vex.patch` (ints).
- `vmm.toml` `[package]` supports optional `vex = ">=0.2.0"` (validated via `SemVer::matches_req`) and
  `toolchain = "0.2.0"` (read by `vexup`).

## `vexup` Layout & Multicall Shims (`src/vexup.rs`, `src/bin/vexup.rs`)
- `~/.vex/bin/{vexup, vex, vmm, vex-lsp}`: `vex`, `vmm` and `vex-lsp` are symlinks/hardlinks to `vexup`.
- `~/.vex/toolchains/<ver>/{bin/{vex,vmm,vexup}, share/vex/std}`: side-by-side installed Vex toolchains. Because `vex` resolves `std` relative to `current_exe()` (`<exe>/../../share/vex/std`), each installed toolchain uses its own matching `std` automatically.
- `~/.vex/toolchain/zig-<ZIG_VERSION>`: shared across all installed Vex toolchains.
- Resolution order when a shim is invoked:
  1. `+<version>` first argument (`vex +0.2.0 build ...`)
  2. `VEXUP_TOOLCHAIN` env var
  3. `.vex-version` file or `vmm.toml` `[package] toolchain = "..."` in cwd or any ancestor
  4. `~/.vex/default` (or newest installed toolchain)

## Release server
- Releases are GitHub Releases of `thomasgoossen04/Vex` (`DEFAULT_SERVER` / `DEFAULT_REPO`); `$VEXUP_SERVER` and
  `$VEXUP_REPO` override them. A server other than `https://github.com` is treated as Forgejo / Gitea
  (`<server>/api/v1/repos/<repo>/releases`).
- `$VEXUP_TOKEN` (else `$GITHUB_TOKEN`) is sent as an API token: it lifts GitHub's anonymous rate limit.
- Each release carries one archive per host, `vex-<ver>-<target>.tar.gz` (`.zip` on Windows), for `x86_64-linux`,
  `aarch64-linux`, `aarch64-macos`, `x86_64-macos` and `x86_64-windows`, laid out as `bin/{vex,vmm,vexup}` plus
  `share/vex/{std,pkgs/<name>}`, and optionally `sha256sums.txt`, which `vexup` and `install.sh` verify against.

## Release workflow (`.github/workflows/release.yml`)
- Started by hand (Actions → release → Run workflow) on `main`, with an optional version (default: bump the
  patch) and a pre-release flag. The `authorize` job refuses anyone but the repository owner.
- It runs no tests (the commit is assumed to be good; `ci.yml` is a separate manual workflow). It runs
  `scripts/bump-version.sh` (skipped when the version already matches `Cargo.toml`), commits as `github-actions[bot]`, tags `v<ver>` and pushes both atomically, so the
  release stops if `main` moved in the meantime.
- `scripts/package.sh` builds the archives on Linux runners only: `ubuntu-24.04` (`x86_64-linux` and, with MinGW,
  `x86_64-windows`), `ubuntu-24.04-arm` (`aarch64-linux`) and a second `ubuntu-24.04` job that cross-compiles
  `aarch64-macos` and `x86_64-macos` with `cargo zigbuild` (hosted macOS arm64 runners were often unavailable and
  stalled releases; on a Mac, `package.sh` builds the macOS targets with plain `cargo build`).
  Linux binaries are static musl builds, so they run on any distro.
- The `publish` job writes `sha256sums.txt` and creates the GitHub Release with generated notes; the `docs` job
  runs `scripts/build-docs.sh` and uploads `target/pages`, and the separate `pages` job deploys it to GitHub
  Pages (source: GitHub Actions). Deploying in the uploading job raced with the artifact becoming visible.

## Bootstrap installers
- `install.sh` (Linux/macOS) and `install.ps1` (Windows) work both as `curl ... | sh` / `irm ... | iex` remote
  binary bootstraps and as `./install.sh` local source builds into `~/.vex`.
- Both installers and `vexup install/update` invoke the newly installed `bin/vex toolchain install`
  directly so project overrides and older shims cannot select a different Zig pin. `--no-zig`
  (PowerShell `-NoZig`) skips this step. The previous opt-in flags remain accepted.
