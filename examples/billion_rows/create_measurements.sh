#!/usr/bin/env bash
# Generate the 1BRC input file (data/measurements.txt) with the official generator.
#
#   ./create_measurements.sh [rows]     # default: 1000000000 (~13 GB)
#
# Fetches CreateMeasurements.java from github.com/gunnarmorling/1brc (pinned commit)
# and runs it as a single-file Java program, so only a JDK 21+ is needed.
set -euo pipefail

ROWS="${1:-1000000000}"
COMMIT="db064194be375edc02d6dbcd21268ad40f7e2869"
URL="https://raw.githubusercontent.com/gunnarmorling/1brc/$COMMIT/src/main/java/dev/morling/onebrc/CreateMeasurements.java"

cd "$(dirname "$0")"
mkdir -p data

if ! [[ "$ROWS" =~ ^[0-9]+$ ]] || (( ROWS < 1 || ROWS > 2147483647 )); then
    echo "usage: $0 [rows]   (1..2147483647)" >&2
    exit 1
fi

if ! command -v java >/dev/null; then
    echo "error: java (JDK 21+) not found on PATH" >&2
    exit 1
fi
JAVA_MAJOR="$(java -version 2>&1 | sed -nE 's/.*version "([0-9]+).*/\1/p' | head -n1)"
if (( ${JAVA_MAJOR:-0} < 21 )); then
    echo "error: JDK 21+ required (found: ${JAVA_MAJOR:-unknown})" >&2
    exit 1
fi

if [[ ! -f data/CreateMeasurements.java ]]; then
    echo "fetching CreateMeasurements.java ($COMMIT)"
    curl -fsSL "$URL" -o data/CreateMeasurements.java.tmp
    mv data/CreateMeasurements.java.tmp data/CreateMeasurements.java
fi

echo "generating $ROWS rows into data/measurements.txt"
cd data
java CreateMeasurements.java "$ROWS"
