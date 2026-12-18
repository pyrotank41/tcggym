#!/bin/sh
# Build the desktop interface and the Mac app (.app, unsigned). Needs node and npm, and Rust.
set -e
cd "$(dirname "$0")/.."
npm install
npm run build:ui
npm run tauri -- build
echo "App: target/release/bundle/macos/TCGgym.app"
