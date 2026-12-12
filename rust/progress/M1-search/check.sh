#!/bin/sh
# Linux x86-64 with ICU 76. The program itself only uses Rust.
set -eu
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp probe.rs ../../crates/neon/src/notes/pad.rs "$work/"
cp -R ../../crates/neon/src/notes/pad "$work/"
rustc --edition 2024 -O -C overflow-checks=yes -C link-arg=-l:libicuuc.so.76 "$work/probe.rs" -o "$work/probe"
"$work/probe"
