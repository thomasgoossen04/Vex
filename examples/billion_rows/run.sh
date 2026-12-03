#!/usr/bin/env bash
# Build and run the 1BRC example in release mode, hiding the huge result line on stdout
# so only build feedback, timings, and verification verdicts appear on stderr.
#
#   ./run.sh [--cuda] [path/to/measurements.txt]     # default: data/measurements.txt
set -euo pipefail

cd "$(dirname "$0")"

VMM_FLAGS=(--release)
APP_ARGS=()
for arg in "$@"; do
    case "$arg" in
        --cuda) VMM_FLAGS+=(-D COMPUTE_BACKEND=cuda) ;;
        *) APP_ARGS+=("$arg") ;;
    esac
done

if command -v vmm >/dev/null 2>&1; then
    VMM="vmm"
elif [[ -x ../../target/release/vmm ]]; then
    VMM="../../target/release/vmm"
elif [[ -x ../../target/debug/vmm ]]; then
    VMM="../../target/debug/vmm"
else
    echo "error: \`vmm\` not found on PATH (and no local build in ../../target/)" >&2
    exit 1
fi

exec "$VMM" run "${VMM_FLAGS[@]}" -- "${APP_ARGS[@]}" > /dev/null
