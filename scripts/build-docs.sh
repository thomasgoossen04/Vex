#!/usr/bin/env bash
# Builds the HTML documentation site into target/pages/ (published to GitHub Pages by the release workflow):
#
#   index.html    `vex docs --std`: standard library and the first-party packages (gpu, ecs, ui, uic, mail, signed, update), tutorial,
#                 guides and the language reference
#   <pkg>.html    each opt-in package in pkgs/ on its own page (gpu, ecs, ui, uic, mail, signed, update)
#   ui-docs.html  interactive UI docs (examples/ui_docs): live component previews, code and API tables, built
#                 as a single-file WebAssembly app and linked from every page above
#
#   scripts/build-docs.sh        # then open target/pages/index.html to preview
set -euo pipefail

cd "$(dirname "$0")/.."

out=target/pages
rm -rf "$out"
mkdir -p "$out"

cargo build --release --locked --bin vex --bin vmm
vex="$PWD/target/release/vex"
vmm="$PWD/target/release/vmm"

# The UI docs use `#embed`, which needs clang >= 19 (CI runners ship older system compilers): make sure the managed
# zig is installed, since it takes priority over system clang/gcc.
"$vex" toolchain install

ui_docs=()
if [ -f examples/ui_docs/vmm.toml ]; then
    ui_docs=(--link "UI docs=ui-docs.html=Interactive docs for the ui and uic packages: live component previews with their code and API tables")
fi

"$vex" docs --std -o "$out/index.html" ${ui_docs[@]+"${ui_docs[@]}"}
for pkg in pkgs/*; do
    [ -f "$pkg/src/lib.vx" ] || continue
    "$vex" docs "$pkg" -o "$out/$(basename "$pkg").html" \
        --link "All docs=index.html=Standard library, tutorial, guides and the language reference" \
        ${ui_docs[@]+"${ui_docs[@]}"}
done

# Interactive UI docs: a single-file WebAssembly build of examples/ui_docs
if [ -f examples/ui_docs/vmm.toml ]; then
    (cd examples/ui_docs && "$vmm" run -- --web-static "$PWD/../../$out/ui-docs.html")
fi

touch "$out/.nojekyll"

echo "Docs site built in $out/"
