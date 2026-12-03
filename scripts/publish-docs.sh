#!/usr/bin/env bash
# Builds the HTML documentation site for GitHub Pages and, with `--push`, publishes it to the `gh-pages` branch:
#
#   index.html   `vex docs --std`: standard library, tutorial, guides and the language reference
#   gpu.html     the opt-in `gpu` package
#   ecs.html     the opt-in `ecs` package
#
#   scripts/publish-docs.sh              # build into target/pages/ only (open target/pages/index.html to check)
#   scripts/publish-docs.sh --push       # build, then force-push target/pages/ as the single commit of `gh-pages`
#   scripts/publish-docs.sh --push --remote upstream
#
# `gh-pages` holds only the latest site (one commit, force-pushed), so old multi-MB pages don't pile up in history.
# One-time GitHub setup: Settings -> Pages -> Source "Deploy from a branch", branch `gh-pages`, folder `/ (root)`.
set -euo pipefail

cd "$(dirname "$0")/.."

push=0
remote=origin
while [ $# -gt 0 ]; do
    case "$1" in
        --push) push=1; shift ;;
        --remote) remote="$2"; shift 2 ;;
        -h | --help) sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "unknown option: $1 (see --help)" >&2; exit 2 ;;
    esac
done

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
touch "$out/.nojekyll" # serve the files as-is, without a Jekyll build

echo "Docs site built in $out/"
[ "$push" = 1 ] || exit 0

url="$(git remote get-url "$remote")"
ver="$("$vex" --version | awk '{print $2}')"
commit="$(git rev-parse --short HEAD)"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp -R "$out"/. "$work"/
git -C "$work" init -q -b gh-pages
git -C "$work" add -A
git -C "$work" commit -q -m "Docs for Vex ${ver} (${commit})"
git -C "$work" push -f "$url" gh-pages
echo "Published docs for Vex ${ver} to the gh-pages branch of ${remote}."
