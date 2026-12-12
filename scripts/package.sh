#!/usr/bin/env bash
# Builds release archives for the GitHub Release `v<version>`, in the layout `vexup` and the installers expect:
# `vex-<ver>-<target>/{bin/{vex,vmm,vexup}, share/vex/{std,pkgs/<name>}}`, as `.tar.gz` (`.zip` for Windows),
# plus `dist/sha256sums.txt` over every archive in `dist/`.
#
#   scripts/package.sh                      # the host target only
#   scripts/package.sh x86_64-windows ...   # the listed targets (the matching Rust target must be installed,
#                                           # with a linker for it, e.g. mingw-w64 for x86_64-windows;
#                                           # Linux targets build static musl binaries; macOS targets
#                                           # need cargo-zigbuild and zig when not built on a Mac)
#
# Targets: x86_64-linux, aarch64-linux, aarch64-macos, x86_64-macos, x86_64-windows.
# Upload the result with e.g. `gh release create v<ver> dist/*`.
set -euo pipefail

cd "$(dirname "$0")/.."

ver="$(sed -n 's/^version = "\([0-9.]*\)"$/\1/p' Cargo.toml | head -n1)"
[ -n "$ver" ] || { echo "package.sh: no version in Cargo.toml" >&2; exit 1; }

host_target() {
    local arch os
    case "$(uname -m)" in
        x86_64 | amd64) arch=x86_64 ;;
        aarch64 | arm64) arch=aarch64 ;;
        *) echo "package.sh: unsupported host architecture $(uname -m)" >&2; exit 1 ;;
    esac
    case "$(uname -s)" in
        Linux) os=linux ;;
        Darwin) os=macos ;;
        *) echo "package.sh: unsupported host OS $(uname -s)" >&2; exit 1 ;;
    esac
    echo "${arch}-${os}"
}

rust_target() {
    case "$1" in
        # Linux builds are static musl binaries, so they run on any distro regardless of its glibc version.
        x86_64-linux) echo x86_64-unknown-linux-musl ;;
        aarch64-linux) echo aarch64-unknown-linux-musl ;;
        aarch64-macos) echo aarch64-apple-darwin ;;
        x86_64-macos) echo x86_64-apple-darwin ;;
        x86_64-windows) echo x86_64-pc-windows-gnu ;;
        *) echo "package.sh: unknown target '$1'" >&2; exit 2 ;;
    esac
}

# Copies std and every opt-in package (pkgs/<name> with src/lib.vx) into the staged `share/vex`.
stage_share() {
    local share="$1/share/vex"
    mkdir -p "$share/std"
    awk -v v="$ver" '!done && /^version = "/ { print "version = \"" v "\""; done = 1; next } { print }' \
        std/vmm.toml > "$share/std/vmm.toml"
    cp -R std/src "$share/std/src"
    cp -R std/emitters "$share/std/emitters"
    if [ -d std/third_party ]; then cp -R std/third_party "$share/std/third_party"; fi
    for pkg in pkgs/*; do
        [ -f "$pkg/src/lib.vx" ] || continue
        local name
        name="$(basename "$pkg")"
        mkdir -p "$share/pkgs/$name"
        # `if`, not `[ ] && cmd`: a false test as the loop's last command would make stage_share fail under `set -e`.
        if [ -f "$pkg/vmm.toml" ]; then cp "$pkg/vmm.toml" "$share/pkgs/$name/vmm.toml"; fi
        cp -R "$pkg/src" "$share/pkgs/$name/src"
        if [ -d "$pkg/emitters" ]; then cp -R "$pkg/emitters" "$share/pkgs/$name/emitters"; fi
        if [ -d "$pkg/emitter" ]; then cp -R "$pkg/emitter" "$share/pkgs/$name/emitter"; fi
        # Vendored C / C++ sources a package compiles into programs.
        if [ -d "$pkg/native" ]; then cp -R "$pkg/native" "$share/pkgs/$name/native"; fi
        # Programs that come with a package (the update launcher and release tool), as sources.
        for tool in "$pkg"/tools/*/; do
            [ -f "$tool/vmm.toml" ] || continue
            local dest
            dest="$share/pkgs/$name/tools/$(basename "$tool")"
            mkdir -p "$dest"
            cp "$tool/vmm.toml" "$dest/vmm.toml"
            cp -R "$tool/src" "$dest/src"
        done
    done
}

package() {
    local target="$1" rt exe="" stage
    rt="$(rust_target "$target")"
    case "$target" in *-windows) exe=".exe" ;; esac

    echo "==> $target ($rt)"
    # macOS targets cross-compile from Linux with cargo-zigbuild (zig supplies the macOS linker and libSystem
    # stubs), so a release needs no macOS runner; on a Mac, plain cargo builds them natively.
    local build=(cargo build)
    if [[ "$target" == *-macos && "$(uname -s)" != Darwin ]]; then
        build=(cargo zigbuild)
    fi
    "${build[@]}" --release --locked --bins --target "$rt"

    stage="dist/vex-${ver}-${target}"
    rm -rf "$stage"
    mkdir -p "$stage/bin"
    for tool in vex vmm vexup; do
        cp "target/$rt/release/$tool$exe" "$stage/bin/"
    done
    chmod 755 "$stage/bin/"*
    stage_share "$stage"

    if [ -n "$exe" ]; then
        rm -f "dist/vex-${ver}-${target}.zip"
        (cd dist && zip -qr "vex-${ver}-${target}.zip" "vex-${ver}-${target}")
    else
        tar -czf "dist/vex-${ver}-${target}.tar.gz" -C dist "vex-${ver}-${target}"
    fi
    rm -rf "$stage"
}

mkdir -p dist
if [ $# -eq 0 ]; then
    set -- "$(host_target)"
fi
for t in "$@"; do
    package "$t"
done

(
    cd dist
    if command -v sha256sum >/dev/null; then
        sha256sum vex-"${ver}"-*.tar.gz vex-"${ver}"-*.zip 2>/dev/null > sha256sums.txt || true
    else
        shasum -a 256 vex-"${ver}"-*.tar.gz vex-"${ver}"-*.zip 2>/dev/null > sha256sums.txt || true
    fi
)
echo "Archives and sha256sums.txt are in dist/ (version ${ver})."
