#!/usr/bin/env bash
# Pre-bakes all SpeedTree .spt meshes and .wnd wind tables from a Dragon Age:
# Origins install into <game>/paragon/speedtree.
#
# On macOS / Linux, this compiles tools/spt_bake/spt_bake.cpp with mingw-w64
# (i686-w64-mingw32-g++) and invokes it in parallel under Wine against the
# game's 32-bit bin_ship/speedtreert.dll. Gameplay itself never runs Wine.
#
# Usage:
#   ./tools/bake_speedtree.sh [game-dir]
#
# Defaults:
#   game-dir  ${PARAGON_GAME:-$HOME/Games/Dragon Age Origins}

set -euo pipefail

if [[ "${1:-}" == "-h" || "${1:-}" == "--help" ]]; then
    cat <<'EOF'
Usage: ./tools/bake_speedtree.sh [game-dir]

Pre-bakes SpeedTree meshes (.ptree) and wind tables (.pwnd) into
<game-dir>/paragon/speedtree using the game's bin_ship/speedtreert.dll.

Defaults to ${PARAGON_GAME:-$HOME/Games/Dragon Age Origins}.

Environment overrides:
  PARAGON_GAME      Path to the Dragon Age: Origins install
  PARAGON_WINE      Custom Wine binary name/path (macOS / Linux, default: wine)
  PARAGON_SPT_BAKE  Pre-built 32-bit spt_bake.exe path (skips mingw-w64 build)
EOF
    exit 0
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
GAME_DIR="${1:-${PARAGON_GAME:-$HOME/Games/Dragon Age Origins}}"

if [[ ! -d "$GAME_DIR" ]]; then
    echo "error: game install directory not found: $GAME_DIR" >&2
    echo "Pass the install directory as an argument or set PARAGON_GAME." >&2
    exit 1
fi

DLL_FOUND="$(find "$GAME_DIR/bin_ship" -maxdepth 1 -iname 'speedtreert.dll' 2>/dev/null | head -n 1 || true)"
if [[ -z "$DLL_FOUND" ]]; then
    echo "error: bin_ship/speedtreert.dll not found under: $GAME_DIR" >&2
    exit 1
fi

OS_NAME="$(uname -s)"
if [[ "$OS_NAME" == "Darwin" || "$OS_NAME" == "Linux" ]]; then
    if [[ -z "${PARAGON_SPT_BAKE:-}" ]] && ! command -v i686-w64-mingw32-g++ >/dev/null 2>&1; then
        echo "error: i686-w64-mingw32-g++ not found on PATH (needed to build 32-bit spt_bake.exe)." >&2
        if [[ "$OS_NAME" == "Darwin" ]]; then
            echo "Install it with Homebrew:  brew install mingw-w64" >&2
        else
            echo "Install it via your package manager (e.g. apt install g++-mingw-w64-i686)." >&2
        fi
        exit 1
    fi

    WINE_BIN="${PARAGON_WINE:-wine}"
    if ! command -v "$WINE_BIN" >/dev/null 2>&1; then
        echo "error: Wine ($WINE_BIN) not found on PATH." >&2
        if [[ "$OS_NAME" == "Darwin" ]]; then
            echo "Install it with Homebrew:  brew install --cask --no-quarantine wine-stable" >&2
        else
            echo "Install Wine via your package manager, or set PARAGON_WINE." >&2
        fi
        exit 1
    fi
fi

cd "$REPO_ROOT"
exec env CARGO_INCREMENTAL=0 cargo run --release -p paragon-engine --bin bake_speedtree -- "$GAME_DIR"
