#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

if ! rustup target list --installed | grep -q '^wasm32-unknown-unknown$'; then
  echo "Installing Rust target wasm32-unknown-unknown..."
  rustup target add wasm32-unknown-unknown
fi

if ! command -v wasm-bindgen >/dev/null 2>&1; then
  echo "Error: wasm-bindgen-cli is not installed." >&2
  echo "Install it with: cargo install --locked wasm-bindgen-cli" >&2
  exit 1
fi

echo "Building juris-wasm (release, wasm32-unknown-unknown)..."
cargo build --release --target wasm32-unknown-unknown -p juris-wasm

echo "Generating ES module bindings into playground/pkg/..."
rm -rf playground/pkg
wasm-bindgen \
  --target web \
  --out-dir playground/pkg \
  target/wasm32-unknown-unknown/release/juris_wasm.wasm

echo "Done! Serve locally with: python3 -m http.server -d playground 8080"
