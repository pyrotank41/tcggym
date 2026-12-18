#!/bin/sh
# Compile the engine core for WebAssembly. Installs the Rust target if it is missing.
set -e
cd "$(dirname "$0")/.."
rustup target list --installed | grep -q '^wasm32-unknown-unknown$' || rustup target add wasm32-unknown-unknown
cargo build -p tcggym-engine --target wasm32-unknown-unknown --release
echo "OK: tcggym-engine builds for wasm32-unknown-unknown"
