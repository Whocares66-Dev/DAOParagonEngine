#!/usr/bin/env bash
# Unpacks a GOG Dragon Age: Origins - Ultimate Edition installer (Offline Backup
# Installer or Classic multi-part .exe + .bin files) into the target game
# directory and initializes the classic macOS/user BioWare profile folders.
#
# Usage:
#   ./tools/unpack_dao.sh <gog-installer-dir-or-exe> [dest-dir]
#
# Defaults:
#   dest-dir  ${PARAGON_GAME:-$HOME/Games/Dragon Age Origins}
#   profile   ${PARAGON_DOCUMENTS:-$HOME/Documents/BioWare/Dragon Age}

set -euo pipefail

usage() {
    cat <<'EOF'
Usage: ./tools/unpack_dao.sh <gog-installer-dir-or-exe> [dest-dir]

Unpacks GOG Dragon Age: Origins - Ultimate Edition (.exe + .bin parts) using
innoextract into [dest-dir] (default: ${PARAGON_GAME:-$HOME/Games/Dragon Age Origins})
and sets up ~/Documents/BioWare/Dragon Age/{Settings,Characters,AddIns,packages/core/override}.

Supports both GOG "Offline Backup Installers" (1.05 CompatCfg) and "(Classic)"
multi-part downloads — place the .exe and all sibling .bin parts in one folder.
EOF
}

if [[ $# -lt 1 || $# -gt 2 || "${1:-}" == "-h" || "${1:-}" == "--help" ]]; then
    usage
    [[ "${1:-}" == "-h" || "${1:-}" == "--help" ]] && exit 0 || exit 2
fi

SRC="$1"
DEST="${2:-${PARAGON_GAME:-$HOME/Games/Dragon Age Origins}}"
PROFILE="${PARAGON_DOCUMENTS:-$HOME/Documents/BioWare/Dragon Age}"

if ! command -v innoextract >/dev/null 2>&1; then
    echo "error: innoextract not found on PATH." >&2
    if [[ "$(uname -s)" == "Darwin" ]]; then
        echo "Install it with Homebrew:  brew install innoextract" >&2
    else
        echo "Install it via your package manager (e.g. apt install innoextract)." >&2
    fi
    exit 1
fi

# Resolve the Inno Setup .exe entrypoint from either a file path or a folder.
if [[ -f "$SRC" ]]; then
    EXE="$SRC"
elif [[ -d "$SRC" ]]; then
    shopt -s nullglob nocaseglob
    candidates=(
        "$SRC"/setup_dragon_age_origins*.exe
        "$SRC"/setup_*dragon*age*.exe
        "$SRC"/*.exe
    )
    shopt -u nullglob nocaseglob
    EXE=""
    for candidate in "${candidates[@]}"; do
        base_lower="$(basename "$candidate" | tr '[:upper:]' '[:lower:]')"
        # Skip small GOG patch/galaxy helper executables if the main setup exe is also present.
        if [[ "$base_lower" == patch_* || "$base_lower" == galaxy_* ]]; then
            continue
        fi
        EXE="$candidate"
        break
    done
    if [[ -z "$EXE" ]]; then
        echo "error: no GOG installer .exe found in: $SRC" >&2
        exit 1
    fi
else
    echo "error: source path not found: $SRC" >&2
    exit 1
fi

SRC_DIR="$(cd "$(dirname "$EXE")" && pwd)"
EXE_NAME="$(basename "$EXE")"
EXE_PATH="$SRC_DIR/$EXE_NAME"
BIN_COUNT="$(find "$SRC_DIR" -maxdepth 1 -iname '*.bin' | wc -l | tr -d ' ')"

echo "Installer    : $EXE_PATH"
echo "Sibling .bin : $BIN_COUNT file(s)"
echo "Destination  : $DEST"
echo "User profile : $PROFILE"

if [[ "$BIN_COUNT" -eq 0 ]]; then
    echo "warning: no .bin slice files found next to $EXE_NAME — make sure all parts were downloaded into $SRC_DIR." >&2
fi

mkdir -p "$(dirname "$DEST")"
# Keep staging on the same filesystem as $DEST so moving unpacked files is instant.
STAGING="$(mktemp -d "$(dirname "$DEST")/.paragon-dao-unpack.XXXXXX")"
cleanup() {
    rm -rf "$STAGING"
}
trap cleanup EXIT INT TERM

# Inno Setup deduplicates identical files (e.g. >256 stub .tlk files across DLCs) into a single
# chunk and innoextract opens all target files simultaneously. macOS defaults to `ulimit -n 256`,
# which triggers EMFILE unless raised.
if [[ "$(ulimit -n)" != "unlimited" ]] && [[ "$(ulimit -n)" -lt 4096 ]]; then
    ulimit -n 10240 2>/dev/null || ulimit -n 4096 2>/dev/null || true
fi

echo "Extracting installer with innoextract (this unpacks ~25 GB and may take a few minutes)..."
innoextract --gog --silent --progress --output-dir "$STAGING" "$EXE_PATH"

# Older Inno Setup builds place all game files under app/, while GOG Galaxy v2
# (--gog) extracts game files directly at root (leaving a stray 3-file app/ folder).
if [[ -d "$STAGING/app/packages/core" ]]; then
    GAME_SRC="$STAGING/app"
else
    GAME_SRC="$STAGING"
fi

# Also bring along __support/userdocs if innoextract extracted it outside app/.
if [[ ! -d "$GAME_SRC/__support" && -d "$STAGING/__support" ]]; then
    mv "$STAGING/__support" "$GAME_SRC/__support"
fi

mkdir -p "$DEST"
# Preserve any pre-existing baked SpeedTree cache in $DEST/paragon when re-unpacking,
# and skip Inno Setup installer-only scratch folders (tmp, commonappdata, stray app).
for item in "$GAME_SRC"/*; do
    name="$(basename "$item")"
    case "$name" in
        tmp|commonappdata|app) continue ;;
    esac
    rm -rf "$DEST/$name"
    mv "$item" "$DEST/$name"
done

# Validate the unpacked install.
missing=0
for req in "packages/core" "bin_ship/DAOrigins.exe" "bin_ship/speedtreert.dll"; do
    if [[ ! -e "$DEST/$req" ]]; then
        echo "error: expected path missing after unpack: $DEST/$req" >&2
        missing=1
    fi
done
if [[ "$missing" -ne 0 ]]; then
    echo "error: unpacked directory does not look like a complete Dragon Age: Origins install." >&2
    exit 1
fi

# Initialize classic Mac DAO / BioWare user profile folders without overwriting existing user data.
mkdir -p \
    "$PROFILE/Settings" \
    "$PROFILE/packages/core/override" \
    "$PROFILE/AddIns" \
    "$PROFILE/Characters"

USERDOCS="$DEST/__support/userdocs"
if [[ -d "$USERDOCS" ]]; then
    for cfg in DragonAge.ini AddIns.xml offers.xml; do
        if [[ -f "$USERDOCS/$cfg" && ! -e "$PROFILE/Settings/$cfg" ]]; then
            cp "$USERDOCS/$cfg" "$PROFILE/Settings/$cfg"
        fi
    done
fi

echo ""
echo "Unpack complete!"
echo "  Game install : $DEST"
echo "  Configs      : $PROFILE/Settings"
echo "  Mod override : $PROFILE/packages/core/override"
echo "  DLC / AddIns : $PROFILE/AddIns"
echo "  Saves        : $PROFILE/Characters"
echo ""
echo "Next step: bake SpeedTree meshes & wind tables:"
echo "  ./tools/bake_speedtree.sh \"$DEST\""
