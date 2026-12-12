#!/usr/bin/env bash
# Runs the full check suite: build, clippy, compiler tests, the doc tests of std and pkgs/, and the std test
# suite natively (zig + clang), statically linked, under qemu, and cross-compiled for the other platforms.
# Run it before sending a change.
#
#   ./test.sh            run everything (steps whose tools are missing are skipped, not failed)
#   ./test.sh --quick    only build, clippy and the compiler tests
#   ./test.sh --fail-fast  stop at the first failing step
#
# It installs nothing: it uses the zig that `vex` finds (or downloads on first use), and
# skips qemu / Rosetta steps when those are not installed.
set -uo pipefail

cd "$(dirname "$0")"

QUICK=0
FAIL_FAST=0
for arg in "$@"; do
    case "$arg" in
        --quick) QUICK=1 ;;
        --fail-fast) FAIL_FAST=1 ;;
        -h | --help)
            sed -n '2,11p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "unknown option: $arg (see --help)" >&2
            exit 2
            ;;
    esac
done

export CARGO_TERM_COLOR=always
OS="$(uname -s)"
PASSED=()
FAILED=()
SKIPPED=()

if [ -t 1 ]; then
    BOLD=$'\e[1m' GREEN=$'\e[32m' RED=$'\e[31m' YELLOW=$'\e[33m' RESET=$'\e[0m'
else
    BOLD="" GREEN="" RED="" YELLOW="" RESET=""
fi

summary() {
    echo
    echo "${BOLD}== summary ==${RESET}"
    for s in "${PASSED[@]+"${PASSED[@]}"}"; do echo "  ${GREEN}ok${RESET}       $s"; done
    for s in "${SKIPPED[@]+"${SKIPPED[@]}"}"; do echo "  ${YELLOW}skipped${RESET}  $s"; done
    for s in "${FAILED[@]+"${FAILED[@]}"}"; do echo "  ${RED}FAILED${RESET}   $s"; done
    [ ${#FAILED[@]} -eq 0 ]
}

# step NAME COMMAND...: runs the command (from the repo root), records the result.
step() {
    local name="$1"
    shift
    echo
    echo "${BOLD}== $name ==${RESET}"
    if "$@"; then
        PASSED+=("$name")
    else
        FAILED+=("$name")
        echo "${RED}step failed: $name${RESET}"
        if [ "$FAIL_FAST" -eq 1 ]; then
            summary
            exit 1
        fi
    fi
}

skip() {
    echo
    echo "${BOLD}== $1 ==${RESET}"
    echo "${YELLOW}skipped: $2${RESET}"
    SKIPPED+=("$1 ($2)")
}

have() { command -v "$1" >/dev/null 2>&1; }

std_cmd() { (cd std && "$@"); }

step "build compiler" cargo build --locked --bins
step "clippy" cargo clippy --locked --all-targets -- -D warnings
step "toolchain" target/debug/vex toolchain
step "compiler tests" cargo test --locked

if [ "$QUICK" -eq 1 ]; then
    summary
    exit $?
fi

VMM=../target/debug/vmm

step "std tests (native, zig)" std_cmd "$VMM" test
step "std doc tests" std_cmd "$VMM" test --doc

# Doc tests (```vex blocks in `///` comments) of every bundled package.
pkg_doc_tests() {
    local ok=0 p
    for p in pkgs/*/; do
        echo "-- ${p%/}"
        (cd "$p" && ../../target/debug/vmm test --doc) || ok=1
    done
    return $ok
}
step "package doc tests" pkg_doc_tests
step "std tests (math scalar backend)" std_cmd "$VMM" test -D VEX_MATH_BACKEND=scalar math
if have clang; then
    step "std tests (native, clang)" std_cmd "$VMM" test --cc clang
else
    skip "std tests (native, clang)" "clang not installed"
fi

case "$OS" in
    Linux)
        step "std tests (linux-static, musl)" std_cmd "$VMM" test --target linux-static

        run_arm64() {
            std_cmd "$VMM" test --no-run --target linux-arm64-static -D VEX_QEMU=1 || return 1
            # should_panic tests abort; don't let qemu write core files.
            (ulimit -c 0 && cd std && qemu-aarch64 target/aarch64-linux-musl/debug/std-test)
        }
        if have qemu-aarch64; then
            step "std tests (linux-arm64-static, qemu)" run_arm64
        else
            skip "std tests (linux-arm64-static, qemu)" "qemu-aarch64 not installed"
        fi

        for t in macos macos-x64 windows windows-arm64; do
            step "std cross-compile ($t)" std_cmd "$VMM" test --no-run --target "$t"
        done
        ;;
    Darwin)
        run_x64() {
            std_cmd "$VMM" test --no-run --target macos-x64 || return 1
            (cd std && arch -x86_64 target/x86_64-macos/debug/std-test)
        }
        if arch -x86_64 /usr/bin/true 2>/dev/null; then
            step "std tests (macos-x64, Rosetta)" run_x64
        else
            step "std cross-compile (macos-x64)" std_cmd "$VMM" test --no-run --target macos-x64
            SKIPPED+=("running macos-x64 tests (Rosetta not installed)")
        fi
        ;;
    *)
        skip "platform-specific std steps" "unsupported OS $OS"
        ;;
esac

summary
