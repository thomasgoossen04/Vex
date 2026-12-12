#!/usr/bin/env sh
# Vex toolchain installer (`vexup`, `vex` compiler + LSP, `vmm` package manager, and `std`).
#
# Can be run either as a remote one-liner (downloads prebuilt release archives from GitHub Releases)
# or from a local Vex git checkout (builds from source with cargo and installs into ~/.vex):
#
#   curl -fsSL https://raw.githubusercontent.com/thomasgoossen04/Vex/main/install.sh | sh
#   ./install.sh                     # in a git checkout: build from source into ~/.vex/toolchains/<ver>
#   ./install.sh --remote            # download prebuilt release even inside a git checkout
#   ./install.sh --version 0.1.37    # install a specific version from GitHub Releases
#   ./install.sh --link-dev          # build and link this checkout as toolchain `dev`
#   ./install.sh --no-zig            # skip installing the pinned Zig C compiler
#   ./install.sh --prefix /opt/vex   # legacy flat install into <prefix>/{bin,share/vex/std}
#   ./install.sh --uninstall         # remove ~/.vex (and legacy ~/.local/bin/{vex,vmm,vex-lsp})
set -eu
if (set -o pipefail) 2>/dev/null; then
    set -o pipefail
fi

vex_home="${VEX_HOME:-$HOME/.vex}"
server="${VEXUP_SERVER:-https://github.com}"
server="${server%/}"
repo="${VEXUP_REPO:-thomasgoossen04/Vex}"
version="latest"
mode="auto" # auto | local | remote | prefix
prefix=""
link_dev=0
with_zig=1
no_modify_path=0
uninstall=0

while [ $# -gt 0 ]; do
    case "$1" in
        --local | --from-source)
            mode="local"
            shift
            ;;
        --remote)
            mode="remote"
            shift
            ;;
        --version)
            [ $# -ge 2 ] || { echo "install.sh: --version needs a version string" >&2; exit 2; }
            version="${2#v}"
            mode="remote"
            shift 2
            ;;
        --link-dev)
            link_dev=1
            mode="local"
            shift
            ;;
        --prefix)
            [ $# -ge 2 ] || { echo "install.sh: --prefix needs a directory" >&2; exit 2; }
            prefix="$2"
            mode="prefix"
            shift 2
            ;;
        --no-zig)
            with_zig=0
            shift
            ;;
        --with-zig)
            with_zig=1
            shift
            ;;
        --no-modify-path)
            no_modify_path=1
            shift
            ;;
        --uninstall)
            uninstall=1
            shift
            ;;
        -h | --help)
            sed -n '2,14p' "$0" 2>/dev/null | sed 's/^# \{0,1\}//' || true
            exit 0
            ;;
        *)
            echo "install.sh: unknown argument '$1' (try --help)" >&2
            exit 2
            ;;
    esac
done

script_dir=""
case "${0:-}" in
    "" | sh | -sh | */sh | bash | -bash | */bash | dash | -dash | */dash | ash | -ash | */ash | zsh | -zsh | */zsh)
        ;;
    *)
        if [ -f "$0" ]; then
            script_dir="$(cd "$(dirname "$0")" && pwd)"
        fi
        ;;
esac

if [ "$uninstall" = 1 ]; then
    if [ -n "$prefix" ]; then
        rm -fv "$prefix/bin/vex" "$prefix/bin/vmm" "$prefix/bin/vex-lsp" "$prefix/bin/vexup"
        rm -rf "$prefix/share/vex/std"
        echo "removed Vex from $prefix"
    else
        rm -rf "$vex_home"
        echo "removed $vex_home"
        for legacy in "$HOME/.local/bin/vex" "$HOME/.local/bin/vmm" "$HOME/.local/bin/vex-lsp"; do
            [ -e "$legacy" ] && rm -fv "$legacy"
        done
        [ -d "$HOME/.local/share/vex" ] && rm -rf "$HOME/.local/share/vex"
    fi
    exit 0
fi

# Auto-detect whether we are running inside a local Vex git checkout.
if [ "$mode" = "auto" ]; then
    if [ -n "$script_dir" ] && [ -f "$script_dir/Cargo.toml" ] && [ -f "$script_dir/std/src/lib.vx" ]; then
        mode="local"
    else
        mode="remote"
    fi
fi

# Legacy `--prefix <dir>` flat installation (used by system packagers or custom prefixes).
if [ "$mode" = "prefix" ]; then
    [ -n "$script_dir" ] && [ -f "$script_dir/Cargo.toml" ] || {
        echo "install.sh: --prefix requires running from a local Vex source checkout" >&2
        exit 1
    }
    cd "$script_dir"
    echo "Building Vex toolchain (vex, vmm, vexup) in release mode..."
    if ! cargo build --release --offline --bins 2>/dev/null; then
        cargo build --release --bins
    fi
    bindir="$prefix/bin"
    std_dir="$prefix/share/vex/std"
    install -d "$bindir"
    for b in vex vmm vexup; do
        install -m 755 "$script_dir/target/release/$b" "$bindir/$b.new"
        mv -f "$bindir/$b.new" "$bindir/$b"
        echo "installed $bindir/$b"
    done
    cat > "$bindir/vex-lsp.new" <<EOF
#!/usr/bin/env sh
exec "$bindir/vex" lsp "\$@"
EOF
    chmod 755 "$bindir/vex-lsp.new"
    mv -f "$bindir/vex-lsp.new" "$bindir/vex-lsp"
    install -d "$(dirname "$std_dir")"
    rm -rf "$std_dir.new"
    install -d "$std_dir.new"
    prefix_ver="$("$bindir/vex" --version | awk '{print $2}')"
    awk -v v="$prefix_ver" '!done && /^version = "/ { print "version = \"" v "\""; done = 1; next } { print }' \
        "$script_dir/std/vmm.toml" > "$std_dir.new/vmm.toml"
    cp -R "$script_dir/std/src" "$std_dir.new/src"
    if [ -d "$script_dir/std/emitters" ]; then
        cp -R "$script_dir/std/emitters" "$std_dir.new/emitters"
    fi
    if [ -d "$script_dir/std/third_party" ]; then
        cp -R "$script_dir/std/third_party" "$std_dir.new/third_party"
    fi
    rm -rf "$std_dir"
    mv "$std_dir.new" "$std_dir"
    echo "installed $std_dir"
    if [ -d "$script_dir/pkgs" ]; then
        pkgs_dir="$prefix/share/vex/pkgs"
        rm -rf "$pkgs_dir.new"
        install -d "$pkgs_dir.new"
        for pkg in "$script_dir"/pkgs/*; do
            [ -d "$pkg" ] && [ -f "$pkg/src/lib.vx" ] || continue
            pname="$(basename "$pkg")"
            install -d "$pkgs_dir.new/$pname"
            [ -f "$pkg/vmm.toml" ] && cp "$pkg/vmm.toml" "$pkgs_dir.new/$pname/vmm.toml"
            cp -R "$pkg/src" "$pkgs_dir.new/$pname/src"
            [ -d "$pkg/emitters" ] && cp -R "$pkg/emitters" "$pkgs_dir.new/$pname/emitters"
            [ -d "$pkg/emitter" ] && cp -R "$pkg/emitter" "$pkgs_dir.new/$pname/emitter"
            [ -d "$pkg/native" ] && cp -R "$pkg/native" "$pkgs_dir.new/$pname/native"
            for tool in "$pkg"/tools/*/; do
                [ -f "$tool/vmm.toml" ] || continue
                tname="$(basename "$tool")"
                install -d "$pkgs_dir.new/$pname/tools/$tname"
                cp "$tool/vmm.toml" "$pkgs_dir.new/$pname/tools/$tname/vmm.toml"
                cp -R "$tool/src" "$pkgs_dir.new/$pname/tools/$tname/src"
            done
        done
        rm -rf "$pkgs_dir"
        mv "$pkgs_dir.new" "$pkgs_dir"
        echo "installed $pkgs_dir"
    fi
    if [ "$with_zig" = 1 ]; then
        "$bindir/vex" toolchain install
    fi
    exit 0
fi

# Clean up old flat ~/.local/bin/{vex,vmm,vex-lsp} binaries so they don't shadow ~/.vex/bin on PATH
# (only when installing into the user's real ~/.vex home, not a custom $VEX_HOME test directory).
cleanup_legacy_local_bin() {
    [ "$vex_home" = "$HOME/.vex" ] || return 0
    bdir="$vex_home/bin"
    if [ "$bdir" != "$HOME/.local/bin" ]; then
        for old in "$HOME/.local/bin/vex" "$HOME/.local/bin/vmm" "$HOME/.local/bin/vex-lsp"; do
            if [ -e "$old" ] || [ -L "$old" ]; then
                rm -f "$old"
                echo "removed legacy $old (replaced by $bdir)"
            fi
        done
        if [ -d "$HOME/.local/share/vex/std" ]; then
            rm -rf "$HOME/.local/share/vex"
        fi
    fi
}

ensure_path_in_profiles() {
    bdir="$vex_home/bin"
    [ "$no_modify_path" = 1 ] && return 0
    export_line='export PATH="$HOME/.vex/bin:$PATH"'
    for rc in "$HOME/.bashrc" "$HOME/.zshrc" "$HOME/.profile"; do
        if [ -f "$rc" ]; then
            if ! grep -q '\.vex/bin' "$rc" 2>/dev/null; then
                printf '\n# Vex toolchain (vexup)\n%s\n' "$export_line" >> "$rc"
                echo "added $bdir to $rc"
            fi
        fi
    done
    fish_cfg="$HOME/.config/fish/config.fish"
    if [ -f "$fish_cfg" ] && ! grep -q '\.vex/bin' "$fish_cfg" 2>/dev/null; then
        printf '\n# Vex toolchain (vexup)\nfish_add_path -g "$HOME/.vex/bin"\n' >> "$fish_cfg"
        echo "added $bdir to $fish_cfg"
    fi
}

if [ "$mode" = "local" ]; then
    command -v cargo >/dev/null || { echo "install.sh: cargo is not on PATH" >&2; exit 1; }
    cd "$script_dir"
    echo "Building Vex toolchain (vex, vmm, vexup) in release mode..."
    if ! cargo build --release --offline --bins 2>/dev/null; then
        cargo build --release --bins
    fi

    built_vex="$script_dir/target/release/vex"
    built_vmm="$script_dir/target/release/vmm"
    built_vexup="$script_dir/target/release/vexup"
    ver="$("$built_vex" --version | awk '{print $2}')"

    tc_dir="$vex_home/toolchains/$ver"
    rm -rf "$tc_dir.new"
    install -d "$tc_dir.new/bin" "$tc_dir.new/share/vex/std"
    install -m 755 "$built_vex" "$tc_dir.new/bin/vex"
    install -m 755 "$built_vmm" "$tc_dir.new/bin/vmm"
    install -m 755 "$built_vexup" "$tc_dir.new/bin/vexup"
    awk -v v="$ver" '!done && /^version = "/ { print "version = \"" v "\""; done = 1; next } { print }' \
        "$script_dir/std/vmm.toml" > "$tc_dir.new/share/vex/std/vmm.toml"
    cp -R "$script_dir/std/src" "$tc_dir.new/share/vex/std/src"
    if [ -d "$script_dir/std/emitters" ]; then
        cp -R "$script_dir/std/emitters" "$tc_dir.new/share/vex/std/emitters"
    fi
    if [ -d "$script_dir/std/third_party" ]; then
        cp -R "$script_dir/std/third_party" "$tc_dir.new/share/vex/std/third_party"
    fi
    if [ -d "$script_dir/pkgs" ]; then
        install -d "$tc_dir.new/share/vex/pkgs"
        for pkg in "$script_dir"/pkgs/*; do
            [ -d "$pkg" ] && [ -f "$pkg/src/lib.vx" ] || continue
            pname="$(basename "$pkg")"
            install -d "$tc_dir.new/share/vex/pkgs/$pname"
            [ -f "$pkg/vmm.toml" ] && cp "$pkg/vmm.toml" "$tc_dir.new/share/vex/pkgs/$pname/vmm.toml"
            cp -R "$pkg/src" "$tc_dir.new/share/vex/pkgs/$pname/src"
            [ -d "$pkg/emitters" ] && cp -R "$pkg/emitters" "$tc_dir.new/share/vex/pkgs/$pname/emitters"
            [ -d "$pkg/emitter" ] && cp -R "$pkg/emitter" "$tc_dir.new/share/vex/pkgs/$pname/emitter"
            [ -d "$pkg/native" ] && cp -R "$pkg/native" "$tc_dir.new/share/vex/pkgs/$pname/native"
            for tool in "$pkg"/tools/*/; do
                [ -f "$tool/vmm.toml" ] || continue
                tname="$(basename "$tool")"
                install -d "$tc_dir.new/share/vex/pkgs/$pname/tools/$tname"
                cp "$tool/vmm.toml" "$tc_dir.new/share/vex/pkgs/$pname/tools/$tname/vmm.toml"
                cp -R "$tool/src" "$tc_dir.new/share/vex/pkgs/$pname/tools/$tname/src"
            done
        done
    fi
    rm -rf "$tc_dir"
    mv "$tc_dir.new" "$tc_dir"
    echo "installed toolchain $ver -> $tc_dir"

    "$built_vexup" self install-shims
    if [ "$link_dev" = 1 ]; then
        "$built_vexup" link dev "$script_dir" --default
    else
        "$built_vexup" default "$ver"
    fi
else
    # Remote mode: download a prebuilt archive from GitHub Releases (or a Forgejo / Gitea `$VEXUP_SERVER`).
    command -v curl >/dev/null || { echo "install.sh: curl is required" >&2; exit 1; }
    command -v tar >/dev/null || { echo "install.sh: tar is required" >&2; exit 1; }

    os_raw="$(uname -s)"
    arch_raw="$(uname -m)"
    case "$os_raw" in
        Linux) os="linux" ;;
        Darwin) os="macos" ;;
        *) echo "install.sh: unsupported OS '$os_raw' (use install.ps1 on Windows)" >&2; exit 1 ;;
    esac
    case "$arch_raw" in
        x86_64 | amd64) arch="x86_64" ;;
        aarch64 | arm64) arch="aarch64" ;;
        *) echo "install.sh: unsupported architecture '$arch_raw'" >&2; exit 1 ;;
    esac
    target="${arch}-${os}"

    do_curl() {
        set -- -fsSL "$@"
        if [ -n "${VEXUP_TOKEN:-}" ]; then
            set -- -H "Authorization: token $VEXUP_TOKEN" "$@"
        elif [ -n "${GITHUB_TOKEN:-}" ]; then
            set -- -H "Authorization: token $GITHUB_TOKEN" "$@"
        fi
        curl "$@"
    }

    if [ "$version" = "latest" ]; then
        case "$server" in
            https://github.com | http://github.com) api_url="https://api.github.com/repos/$repo/releases/latest" ;;
            *) api_url="$server/api/v1/repos/$repo/releases?limit=1" ;;
        esac
        releases_json="$(do_curl "$api_url")"
        tag="$(printf '%s\n' "$releases_json" | grep -o '"tag_name": *"[^"]*"' | head -n1 | sed 's/.*"\([^"]*\)"$/\1/' || true)"
        [ -n "$tag" ] || { echo "install.sh: could not determine latest release from $api_url" >&2; exit 1; }
        ver="${tag#v}"
    else
        ver="${version#v}"
        tag="v$ver"
    fi

    archive="vex-${ver}-${target}.tar.gz"
    download_url="$server/$repo/releases/download/$tag/$archive"
    sums_url="$server/$repo/releases/download/$tag/sha256sums.txt"

    tmp_base="${TMPDIR:-/tmp}"
    work="$(mktemp -d "${tmp_base%/}/vexup-install.XXXXXX")"
    trap 'rm -rf "$work"' EXIT

    echo "Downloading Vex $ver ($target) from $download_url..."
    do_curl -o "$work/$archive" "$download_url"

    if do_curl -o "$work/sha256sums.txt" "$sums_url" 2>/dev/null; then
        expected="$(awk -v f="$archive" '$2 == f || $2 == "*"f {print $1}' "$work/sha256sums.txt" | head -n1)"
        if [ -n "$expected" ]; then
            if command -v sha256sum >/dev/null; then
                actual="$(sha256sum "$work/$archive" | awk '{print $1}')"
            elif command -v shasum >/dev/null; then
                actual="$(shasum -a 256 "$work/$archive" | awk '{print $1}')"
            else
                actual="$expected"
            fi
            [ "$actual" = "$expected" ] || {
                echo "install.sh: SHA-256 mismatch for $archive (expected $expected, got $actual)" >&2
                exit 1
            }
        fi
    fi

    mkdir -p "$work/unpack"
    tar -xzf "$work/$archive" -C "$work/unpack"
    unpacked_root=""
    if [ -f "$work/unpack/bin/vex" ]; then
        unpacked_root="$work/unpack"
    else
        for d in "$work/unpack"/*; do
            if [ -d "$d" ] && [ -f "$d/bin/vex" ]; then
                unpacked_root="$d"
                break
            fi
        done
    fi
    if [ -z "$unpacked_root" ] || [ ! -f "$unpacked_root/bin/vex" ]; then
        echo "install.sh: release archive $archive did not contain bin/vex" >&2
        exit 1
    fi

    tc_dir="$vex_home/toolchains/$ver"
    mkdir -p "$vex_home/toolchains"
    rm -rf "$tc_dir"
    mv "$unpacked_root" "$tc_dir"
    chmod 755 "$tc_dir/bin/"*

    "$tc_dir/bin/vexup" self install-shims
    "$tc_dir/bin/vexup" default "$ver"
fi

cleanup_legacy_local_bin
ensure_path_in_profiles

if [ "$with_zig" = 1 ]; then
    "$tc_dir/bin/vex" toolchain install
fi

echo
"$vex_home/bin/vexup" status
case ":$PATH:" in
    *":$vex_home/bin:"*) ;;
    *)
        echo
        echo "To use Vex in your current shell, run:"
        echo "  export PATH=\"$vex_home/bin:\$PATH\""
        ;;
esac
