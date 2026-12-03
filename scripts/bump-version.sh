#!/usr/bin/env bash
# Sets the Vex version in every file that carries it: Cargo.toml, Cargo.lock, std/vmm.toml and
# editors/vscode/package.json.
#
#   scripts/bump-version.sh 0.2.1
set -euo pipefail

ver="${1:-}"
if ! [[ "$ver" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "usage: $0 <major>.<minor>.<patch>" >&2
    exit 2
fi

cd "$(dirname "$0")/.."

# Replaces the first line of file `$1` matching the ERE `$2` with `$3`, keeping its indentation.
# Portable awk instead of GNU-only `sed -i` (BSD sed on macOS treats `-E` differently).
bump_first() {
    awk -v re="$2" -v repl="$3" '
        !done && $0 ~ re { match($0, /^[ \t]*/); print substr($0, 1, RLENGTH) repl; done = 1; next }
        { print }
    ' "$1" > "$1.tmp" && mv "$1.tmp" "$1"
}

bump_first Cargo.toml '^version = "[0-9]+[.][0-9]+[.][0-9]+"$' "version = \"${ver}\""
awk -v ver="$ver" '
    $0 == "name = \"vex\"" { in_vex = 1; print; next }
    in_vex && /^version = "/ { print "version = \"" ver "\""; in_vex = 0; next }
    { in_vex = 0; print }
' Cargo.lock > Cargo.lock.tmp && mv Cargo.lock.tmp Cargo.lock
bump_first std/vmm.toml '^version = "[0-9]+[.][0-9]+[.][0-9]+"$' "version = \"${ver}\""
bump_first editors/vscode/package.json '^[ \t]*"version": "[0-9]+[.][0-9]+[.][0-9]+",$' "\"version\": \"${ver}\","

echo "Vex version set to ${ver}. Commit, then tag: git tag v${ver}"
