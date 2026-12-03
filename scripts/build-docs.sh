#!/usr/bin/env bash
# Builds the HTML documentation site into target/pages/ (published to GitHub Pages by the release workflow):
#
#   index.html   `vex docs --std`: standard library, tutorial, guides and the language reference
#   <pkg>.html   each opt-in package in pkgs/ (gpu, ecs)
#
#   scripts/build-docs.sh        # then open target/pages/index.html to preview
set -euo pipefail

cd "$(dirname "$0")/.."

out=target/pages
rm -rf "$out"
mkdir -p "$out"

cargo build --release --locked --bin vex
vex=target/release/vex

"$vex" docs --std -o "$out/index.html"
for pkg in pkgs/*; do
    [ -f "$pkg/src/lib.vx" ] || continue
    "$vex" docs "$pkg" -o "$out/$(basename "$pkg").html"
done
touch "$out/.nojekyll"

echo "Docs site built in $out/"
