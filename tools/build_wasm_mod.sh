#!/usr/bin/env bash
set -euo pipefail

# Build a Paragon WASM mod crate to `wasm32-wasip2` and copy the resulting `.wasm`
# next to its `modinfo.json`.
#
# Usage: ./tools/build_wasm_mod.sh mods/photocam [output_name.wasm]

if [[ $# -lt 1 ]]; then
  echo "Usage: $0 <mod_dir> [output.wasm]" >&2
  exit 1
fi

MOD_DIR="$1"
MANIFEST="$MOD_DIR/Cargo.toml"

if [[ ! -f "$MANIFEST" ]]; then
  echo "Missing Cargo.toml in $MOD_DIR" >&2
  exit 1
fi

export PATH="$HOME/.cargo/bin:$PATH"

cargo build --manifest-path "$MANIFEST" --target wasm32-wasip2 --release

PKG_NAME=$(awk -F'"' '/^name[[:space:]]*=/{print $2; exit}' "$MANIFEST")
WASM_SRC="$MOD_DIR/target/wasm32-wasip2/release/${PKG_NAME}.wasm"
WASM_OUT="${2:-$MOD_DIR/${PKG_NAME}.wasm}"

if [[ ! -f "$WASM_SRC" ]]; then
  echo "Expected compiled component at $WASM_SRC" >&2
  exit 1
fi

cp "$WASM_SRC" "$WASM_OUT"
echo "Built $WASM_OUT ($(wc -c < "$WASM_OUT" | tr -d ' ') bytes)"
