#!/usr/bin/env bash
# Usage: bash check.sh path/to/rust [output-directory] [bench]
# Requires cargo and rustc 1.88+ in PATH.
set -euo pipefail
base="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$1" && pwd)"
export CARGO_TARGET_DIR="${2:-$base/tempo-target}"
cargo build --manifest-path "$repo/Cargo.toml" --frozen --release -p pianino-assist -p pianino-midi
d="$CARGO_TARGET_DIR/release"
rustc --edition 2024 -O -C overflow-checks=yes "$base/check.rs" \
 --extern pianino_midi="$d/libpianino_midi.rlib" \
 --extern pianino_assist="$d/libpianino_assist.rlib" \
 -L dependency="$d/deps" -o "$CARGO_TARGET_DIR/check"
rc=0
for task in varied stress
do
    count=3000
    if [[ "$task" == stress ]]; then count=15000; fi
    "$CARGO_TARGET_DIR/check" "$count" "$task" > "$CARGO_TARGET_DIR/$task.csv"
    if [[ "$(wc -l < "$CARGO_TARGET_DIR/$task.csv")" != 1 ]]; then
        echo "Divergence: $CARGO_TARGET_DIR/$task.csv" >&2
        rc=1
    fi
done
if [[ "${3:-}" == "bench" ]]; then
    rustc --edition 2024 -O -C overflow-checks=yes "$base/peak.rs" \
        --extern pianino_midi="$d/libpianino_midi.rlib" \
        --extern pianino_assist="$d/libpianino_assist.rlib" \
        -L dependency="$d/deps" -o "$CARGO_TARGET_DIR/peak"
    "$CARGO_TARGET_DIR/peak" 3 >"$CARGO_TARGET_DIR/peak.csv"
    "$CARGO_TARGET_DIR/peak" 3 wide >"$CARGO_TARGET_DIR/peak_wide.csv"
fi
exit "$rc"
