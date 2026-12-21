#!/usr/bin/env bash
set -euo pipefail

# Build one or all Paragon WASM mod crates to `wasm32-wasip2` with scrubbed local paths
# and copy each resulting `.wasm` next to its `modinfo.json`.
#
# Usage:
#   ./tools/build_wasm_mod.sh --all
#   ./tools/build_wasm_mod.sh mods/photocam [output_name.wasm]

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

export PATH="$HOME/.cargo/bin:$PATH"

CARGO_HOME_DIR="${CARGO_HOME:-$HOME/.cargo}"
REMAP_FLAGS="--remap-path-prefix=${CARGO_HOME_DIR}=/cargo --remap-path-prefix=${REPO_ROOT}=/paragon"
if [[ -n "${HOME:-}" ]]; then
  REMAP_FLAGS="${REMAP_FLAGS} --remap-path-prefix=${HOME}=/build"
fi

ensure_wasm_target() {
  if command -v rustup >/dev/null 2>&1; then
    if ! rustup target list --installed | grep -qx 'wasm32-wasip2'; then
      echo "error: missing Rust target 'wasm32-wasip2'. Install it with: rustup target add wasm32-wasip2" >&2
      exit 1
    fi
  fi
}

build_one_mod() {
  local mod_dir="$1"
  local explicit_out="${2:-}"
  local manifest="$mod_dir/Cargo.toml"

  if [[ ! -f "$manifest" ]]; then
    echo "Missing Cargo.toml in $mod_dir" >&2
    exit 1
  fi

  CARGO_INCREMENTAL=0 \
  RUSTFLAGS="${RUSTFLAGS:+${RUSTFLAGS} }${REMAP_FLAGS}" \
  cargo build --manifest-path "$manifest" --target wasm32-wasip2 --release

  local pkg_name
  pkg_name="$(awk -F'"' '/^name[[:space:]]*=/{print $2; exit}' "$manifest")"
  local wasm_src="$mod_dir/target/wasm32-wasip2/release/${pkg_name}.wasm"
  local wasm_out="${explicit_out:-$mod_dir/${pkg_name}.wasm}"

  if [[ ! -f "$wasm_src" ]]; then
    echo "Expected compiled component at $wasm_src" >&2
    exit 1
  fi

  cp "$wasm_src" "$wasm_out"
  echo "Built $wasm_out ($(wc -c < "$wasm_out" | tr -d ' ') bytes)"
}

ensure_wasm_target

if [[ $# -eq 0 || "$1" == "--all" ]]; then
  built=0
  for mod_dir in "$REPO_ROOT/mods"/*; do
    if [[ -d "$mod_dir" && -f "$mod_dir/Cargo.toml" && -f "$mod_dir/modinfo.json" ]]; then
      build_one_mod "$mod_dir"
      built=$((built + 1))
    fi
  done
  if [[ "$built" -eq 0 ]]; then
    echo "No WASM mod crates found under $REPO_ROOT/mods" >&2
    exit 1
  fi
else
  build_one_mod "$1" "${2:-}"
fi
