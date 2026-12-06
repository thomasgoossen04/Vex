#!/usr/bin/env bash
# Installs the current repo state as the active Vex toolchain (like `vexup update`, but built from this
# checkout instead of downloaded from a release server): builds vex/vmm/vexup in release mode, copies them
# plus std/ and pkgs/ into ~/.vex/toolchains/<version>, refreshes the shims and makes it the default.
#
#   ./update_local.sh            # build + install + activate
#   ./update_local.sh --link-dev # also link this checkout as the `dev` toolchain (uses target/release live)
#
# Honors $VEX_HOME (default ~/.vex). Never touches shell profiles or the network.
set -euo pipefail
cd "$(dirname "$0")"
exec ./install.sh --local --no-modify-path "$@"
