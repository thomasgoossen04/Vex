#!/usr/bin/env bash
# The whole update loop on this machine: build greet 1.0.0, publish 2.0.0 to a local web server, and let
# 1.0.0 update itself. Everything happens in a temporary directory. Needs a built compiler
# (`cargo build`) and python3 for the web server.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
vmm="$repo/target/debug/vmm"
[ -x "$vmm" ] || { echo "demo.sh: build the compiler first (cargo build)" >&2; exit 1; }

work="$(mktemp -d)"
server=""
cleanup() {
    if [ -n "$server" ]; then kill "$server" 2>/dev/null || true; fi
    rm -rf "$work"
}
trap cleanup EXIT

step() { printf '\n== %s ==\n' "$*"; }

step "build the release tool"
cp -R "$repo/pkgs/update/tools/vxrelease" "$work/vxrelease-src"
rm -rf "$work/vxrelease-src/target"
(cd "$work/vxrelease-src" && "$vmm" build -q)
vxrelease="$work/vxrelease-src/target/debug/vxrelease"

step "make a signing key and build it into the program"
mkdir -p "$work/project" "$work/install" "$work/dist" "$work/feed"
cp -R "$here/vmm.toml" "$here/src" "$work/project/"
rm "$work/project/src/keys.json"
"$vxrelease" keygen --id demo --key "$work/vendor.key" --keyring "$work/project/src/keys.json"

step "build and install greet 1.0.0"
echo 1.0.0 > "$work/project/src/version.txt"
(cd "$work/project" && "$vmm" build -q)
cp "$work/project/target/debug/self_updating_cli" "$work/install/greet"

step "build greet 2.0.0 and publish it"
echo 2.0.0 > "$work/project/src/version.txt"
(cd "$work/project" && "$vmm" build -q)
cp "$work/project/target/debug/self_updating_cli" "$work/dist/greet"
"$vxrelease" pack "$work/dist/greet" --out "$work/feed/greet-2.0.0.tar.gz"
port=8765
os="$(uname -s | tr '[:upper:]' '[:lower:]' | sed 's/darwin/macos/')"
arch="$(uname -m | sed 's/arm64/aarch64/; s/amd64/x86_64/')"
cat > "$work/feed/release.toml" <<TOML
product = "greet"
version = "2.0.0"
[[asset]]
os = "$os"
arch = "$arch"
file = "greet-2.0.0.tar.gz"
url = "http://127.0.0.1:$port/greet-2.0.0.tar.gz"
TOML
"$vxrelease" sign "$work/feed/release.toml" --key "$work/vendor.key" --out "$work/feed/stable.json"
python3 -m http.server "$port" --bind 127.0.0.1 --directory "$work/feed" >/dev/null 2>&1 &
server=$!
sleep 1

export GREET_FEED="http://127.0.0.1:$port/{channel}.json"
export GREET_DATA="$work/data"
export GREET_UPDATE=notify    # even when this runs in CI
greet="$work/install/greet"

step "the installed program"
"$greet" Ada
step "greet self-update"
"$greet" self-update
step "the installed program now"
"$greet" Ada
step "greet self-update, again"
"$greet" self-update
