#!/usr/bin/env bash
# Downloads the Windows depot of Dragon Age: Origins from Steam onto macOS or
# Linux using either DepotDownloader or Valve's steamcmd, then initializes the
# BioWare user profile folders.
#
# Usage:
#   ./tools/download_steam_dao.sh [options] [dest-dir]
#
# Options:
#   --user <name>            Steam account username (prompts if omitted for steamcmd;
#                            uses QR login if omitted for DepotDownloader)
#   --app <id>               Steam App ID (default: 47810, Ultimate Edition;
#                            pass 17450 for Standard Edition)
#   --tool <auto|depotdownloader|steamcmd>
#                            Downloader to use (default: auto)
#   -h, --help               Show this help
#
# Defaults:
#   dest-dir  ${PARAGON_GAME:-$HOME/Games/Dragon Age Origins}
#   profile   ${PARAGON_DOCUMENTS:-$HOME/Documents/BioWare/Dragon Age}

set -euo pipefail

usage() {
    cat <<'EOF'
Usage: ./tools/download_steam_dao.sh [options] [dest-dir]

Downloads the Windows depot of Dragon Age: Origins from your Steam library into
[dest-dir] (default: ${PARAGON_GAME:-$HOME/Games/Dragon Age Origins}) and creates
~/Documents/BioWare/Dragon Age/{Settings,Characters,AddIns,packages/core/override}.

Options:
  --user <name>            Steam username (DepotDownloader defaults to -qr if omitted)
  --app <id>               Steam App ID (default: 47810 Ultimate Edition; 17450 Standard)
  --tool <auto|depotdownloader|steamcmd>
                           Downloader backend (default: auto)
  -h, --help               Show this help

Prerequisites (install one):
  - DepotDownloader (native Apple Silicon & Intel, supports Steam Guard QR login):
      brew tap steamre/tools && brew install depotdownloader
  - SteamCMD (official Valve CLI; requires Rosetta 2 on Apple Silicon):
      brew install --cask steamcmd
EOF
}

APP_ID="47810"
STEAM_USER=""
TOOL="auto"
DEST=""

while [[ $# -gt 0 ]]; do
    case "$1" in
        --user)
            [[ $# -ge 2 ]] || { echo "error: --user requires a Steam username" >&2; exit 2; }
            STEAM_USER="$2"
            shift 2
            ;;
        --app)
            [[ $# -ge 2 ]] || { echo "error: --app requires a numeric Steam App ID" >&2; exit 2; }
            APP_ID="$2"
            shift 2
            ;;
        --tool)
            [[ $# -ge 2 ]] || { echo "error: --tool requires auto, depotdownloader, or steamcmd" >&2; exit 2; }
            TOOL="$2"
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        -*)
            echo "error: unknown option: $1" >&2
            usage >&2
            exit 2
            ;;
        *)
            if [[ -n "$DEST" ]]; then
                echo "error: unexpected extra argument: $1" >&2
                usage >&2
                exit 2
            fi
            DEST="$1"
            shift
            ;;
    esac
done

DEST="${DEST:-${PARAGON_GAME:-$HOME/Games/Dragon Age Origins}}"
PROFILE="${PARAGON_DOCUMENTS:-$HOME/Documents/BioWare/Dragon Age}"

find_depotdownloader() {
    command -v DepotDownloader 2>/dev/null || command -v depotdownloader 2>/dev/null || true
}

find_steamcmd() {
    command -v steamcmd 2>/dev/null || true
}

DD_BIN="$(find_depotdownloader)"
SC_BIN="$(find_steamcmd)"

case "$TOOL" in
    auto)
        if [[ -n "$DD_BIN" ]]; then
            TOOL="depotdownloader"
        elif [[ -n "$SC_BIN" ]]; then
            TOOL="steamcmd"
        else
            echo "error: neither DepotDownloader nor steamcmd was found on PATH." >&2
            if [[ "$(uname -s)" == "Darwin" ]]; then
                echo "Install one with Homebrew:" >&2
                echo "  brew install --cask steamcmd                  # Valve official CLI (requires Rosetta 2 on Apple Silicon)" >&2
                echo "  brew tap steamre/tools && brew install depotdownloader   # native arm64/x64, supports QR login" >&2
            else
                echo "Install DepotDownloader (https://github.com/SteamRE/DepotDownloader) or steamcmd." >&2
            fi
            exit 1
        fi
        ;;
    depotdownloader)
        if [[ -z "$DD_BIN" ]]; then
            echo "error: DepotDownloader not found on PATH." >&2
            exit 1
        fi
        ;;
    steamcmd)
        if [[ -z "$SC_BIN" ]]; then
            echo "error: steamcmd not found on PATH." >&2
            exit 1
        fi
        ;;
    *)
        echo "error: invalid --tool value '$TOOL' (expected auto, depotdownloader, or steamcmd)" >&2
        exit 2
        ;;
esac

mkdir -p "$DEST"
DEST="$(cd "$DEST" && pwd)"

echo "Steam App ID : $APP_ID"
echo "Downloader   : $TOOL"
echo "Destination  : $DEST"
echo "User profile : $PROFILE"
echo ""

if [[ "$TOOL" == "depotdownloader" ]]; then
    args=(-app "$APP_ID" -os windows -dir "$DEST" -validate)
    if [[ -n "$STEAM_USER" ]]; then
        args+=(-username "$STEAM_USER")
    else
        echo "No --user given; using Steam Mobile App QR login (-qr)..."
        args+=(-qr)
    fi
    "$DD_BIN" "${args[@]}"
else
    if [[ -z "$STEAM_USER" ]]; then
        read -r -p "Steam username: " STEAM_USER
        if [[ -z "$STEAM_USER" ]]; then
            echo "error: Steam username is required for steamcmd." >&2
            exit 2
        fi
    fi
    echo "Launching steamcmd (enter your password and Steam Guard code when prompted)..."
    "$SC_BIN" \
        +@sSteamCmdForcePlatformType windows \
        +force_install_dir "$DEST" \
        +login "$STEAM_USER" \
        +app_update "$APP_ID" validate \
        +quit
fi

# Validate the downloaded install (case-insensitive to handle NTFS/APFS/ext4).
has_core="$(find "$DEST" -maxdepth 2 -type d -ipath "$DEST/packages/core" 2>/dev/null | head -n 1 || true)"
has_exe="$(find "$DEST" -maxdepth 2 -type f -ipath "$DEST/bin_ship/daorigins.exe" 2>/dev/null | head -n 1 || true)"
has_spt="$(find "$DEST" -maxdepth 2 -type f -ipath "$DEST/bin_ship/speedtreert.dll" 2>/dev/null | head -n 1 || true)"

if [[ -z "$has_core" || -z "$has_exe" || -z "$has_spt" ]]; then
    echo "error: downloaded directory does not look like a complete Dragon Age: Origins install:" >&2
    [[ -z "$has_core" ]] && echo "  missing: packages/core" >&2
    [[ -z "$has_exe" ]] && echo "  missing: bin_ship/DAOrigins.exe" >&2
    [[ -z "$has_spt" ]] && echo "  missing: bin_ship/speedtreert.dll" >&2
    exit 1
fi

# Initialize classic Mac DAO / BioWare user profile folders without overwriting existing user data.
mkdir -p \
    "$PROFILE/Settings" \
    "$PROFILE/packages/core/override" \
    "$PROFILE/AddIns" \
    "$PROFILE/Characters"

echo ""
echo "Steam depot download complete!"
echo "  Game install : $DEST"
echo "  Configs      : $PROFILE/Settings"
echo "  Mod override : $PROFILE/packages/core/override"
echo "  DLC / AddIns : $PROFILE/AddIns"
echo "  Saves        : $PROFILE/Characters"
echo ""
echo "Next step: bake SpeedTree meshes & wind tables:"
echo "  ./tools/bake_speedtree.sh \"$DEST\""
