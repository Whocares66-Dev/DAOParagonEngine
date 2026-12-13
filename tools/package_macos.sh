#!/usr/bin/env bash
# Packages Paragon (paragon-launcher + paragon) into a self-contained macOS
# Paragon.app bundle and compressed Paragon-<hash>-macos-<arch>.dmg disk image.
#
# Both binaries statically link PhysX and LGPL Bink-only FFmpeg, so the
# resulting bundle requires no Homebrew runtime dylibs.
#
# Usage:
#   ./tools/package_macos.sh [--out <dir>] [--no-build] [--app-only]

set -euo pipefail

usage() {
    cat <<'EOF'
Usage: ./tools/package_macos.sh [options]

Options:
  --out <dir>   Output directory (default: <repo>/target/macos)
  --no-build    Reuse existing target/release/{paragon,paragon-launcher} binaries
  --app-only    Create Paragon.app only (skip creating the .dmg)
  -h, --help    Show this help
EOF
}

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

OUT_DIR="$REPO_ROOT/target/macos"
DO_BUILD=1
MAKE_DMG=1

while [[ $# -gt 0 ]]; do
    case "$1" in
        --out)
            [[ $# -ge 2 ]] || { echo "error: --out requires a directory argument" >&2; exit 2; }
            OUT_DIR="$2"
            shift 2
            ;;
        --no-build)
            DO_BUILD=0
            shift
            ;;
        --app-only)
            MAKE_DMG=0
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "error: unknown option: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "error: tools/package_macos.sh must be run on macOS." >&2
    exit 1
fi

if [[ "$DO_BUILD" -eq 1 ]]; then
    echo "Building release binaries (paragon + paragon-launcher) with scrubbed paths..."
    CARGO_HOME_DIR="${CARGO_HOME:-$HOME/.cargo}"
    REMAP_FLAGS="--remap-path-prefix=${CARGO_HOME_DIR}=/cargo --remap-path-prefix=${REPO_ROOT}=/paragon"
    if [[ -n "${HOME:-}" ]]; then
        REMAP_FLAGS="${REMAP_FLAGS} --remap-path-prefix=${HOME}=/build"
    fi
    (
        cd "$REPO_ROOT" && \
        CARGO_INCREMENTAL=0 \
        RUSTFLAGS="${RUSTFLAGS:+${RUSTFLAGS} }${REMAP_FLAGS}" \
        cargo build --release -p paragon -p paragon-launcher
    )
fi

LAUNCHER_BIN="$REPO_ROOT/target/release/paragon-launcher"
GAME_BIN="$REPO_ROOT/target/release/paragon"

for bin in "$LAUNCHER_BIN" "$GAME_BIN"; do
    if [[ ! -x "$bin" ]]; then
        echo "error: missing release binary: $bin (run without --no-build)" >&2
        exit 1
    fi
done

# Verify neither binary links Homebrew or other non-system dylibs.
for bin in "$LAUNCHER_BIN" "$GAME_BIN"; do
    non_system="$(otool -L "$bin" | tail -n +2 | awk '{print $1}' | grep -Ev '^(/System/Library/|/usr/lib/|@)' || true)"
    if [[ -n "$non_system" ]]; then
        echo "error: $bin links non-system dynamic libraries:" >&2
        echo "$non_system" >&2
        exit 1
    fi
done

VERSION="$(awk -F'"' '/^version = "/ { print $2; exit }' "$REPO_ROOT/Cargo.toml")"
VERSION="${VERSION:-0.1.0}"
GIT_HASH="$(git -C "$REPO_ROOT" rev-parse --short HEAD 2>/dev/null || echo "$VERSION")"
if ! git -C "$REPO_ROOT" diff --quiet HEAD -- 2>/dev/null; then
    GIT_HASH="${GIT_HASH}-dirty"
fi
ARCH="$(uname -m)"

mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"

APP_DIR="$OUT_DIR/Paragon.app"
rm -rf "$APP_DIR"
mkdir -p \
    "$APP_DIR/Contents/MacOS" \
    "$APP_DIR/Contents/Resources" \
    "$APP_DIR/Contents/Resources/Licenses"

cp "$LAUNCHER_BIN" "$APP_DIR/Contents/MacOS/paragon-launcher"
cp "$GAME_BIN" "$APP_DIR/Contents/MacOS/paragon"
chmod +x "$APP_DIR/Contents/MacOS/paragon-launcher" "$APP_DIR/Contents/MacOS/paragon"
strip -x "$APP_DIR/Contents/MacOS/paragon-launcher" "$APP_DIR/Contents/MacOS/paragon"

# Generate AppIcon.icns from the launcher art if iconutil & sips are available.
ICON_SRC="$REPO_ROOT/crates/paragon-launcher/assets/orzammar_concept.png"
ICON_PLIST_ENTRY=""
if [[ -f "$ICON_SRC" ]] && command -v sips >/dev/null 2>&1 && command -v iconutil >/dev/null 2>&1; then
    ICON_TMP="$(mktemp -d "${TMPDIR:-/tmp}/paragon-icon.XXXXXX")"
    ICONSET="$ICON_TMP/AppIcon.iconset"
    SQUARE="$ICON_TMP/square.png"
    mkdir -p "$ICONSET"
    sips -c 538 538 "$ICON_SRC" --out "$SQUARE" >/dev/null
    for sz in 16 32 128 256 512; do
        sz2=$((sz * 2))
        sips -z "$sz" "$sz" "$SQUARE" --out "$ICONSET/icon_${sz}x${sz}.png" >/dev/null
        sips -z "$sz2" "$sz2" "$SQUARE" --out "$ICONSET/icon_${sz}x${sz}@2x.png" >/dev/null
    done
    iconutil -c icns "$ICONSET" -o "$APP_DIR/Contents/Resources/AppIcon.icns"
    rm -rf "$ICON_TMP"
    ICON_PLIST_ENTRY="    <key>CFBundleIconFile</key>
    <string>AppIcon</string>"
fi

# Include third-party static library notices if built into ../native-build.
NATIVE_BUILD_DIR="$(cd "$REPO_ROOT/.." && pwd)/native-build"
if [[ -d "$NATIVE_BUILD_DIR" ]]; then
    for notice in PhysX-Apache-2.0.txt FFmpeg-LGPL-2.1.txt; do
        found="$(find "$NATIVE_BUILD_DIR" -maxdepth 3 -path "*/licenses/$notice" -print -quit 2>/dev/null || true)"
        if [[ -n "$found" ]]; then
            cp "$found" "$APP_DIR/Contents/Resources/Licenses/$notice"
        fi
    done
fi

cat > "$APP_DIR/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>Dragon Age: Origins — Paragon</string>
    <key>CFBundleExecutable</key>
    <string>paragon-launcher</string>
    <key>CFBundleIdentifier</key>
    <string>dev.whocares66.paragon</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Paragon</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${GIT_HASH}</string>
${ICON_PLIST_ENTRY}
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <false/>
</dict>
</plist>
EOF

echo "Ad-hoc signing $APP_DIR..."
codesign --force --deep --sign - "$APP_DIR"

# Hardline PII & local-path audit of the signed app bundle before creating the DMG.
"$SCRIPT_DIR/check_pii.sh" --artifact "$APP_DIR"

echo "Built app bundle: $APP_DIR"

if [[ "$MAKE_DMG" -eq 1 ]]; then
    DMG_PATH="$OUT_DIR/Paragon-${GIT_HASH}-macos-${ARCH}.dmg"
    DMG_STAGE="$(mktemp -d "${TMPDIR:-/tmp}/paragon-dmg.XXXXXX")"
    trap 'rm -rf "$DMG_STAGE"' EXIT
    cp -R "$APP_DIR" "$DMG_STAGE/Paragon.app"
    ln -s /Applications "$DMG_STAGE/Applications"
    rm -f "$DMG_PATH"
    echo "Creating disk image: $DMG_PATH..."
    hdiutil create \
        -volname "Paragon" \
        -srcfolder "$DMG_STAGE" \
        -ov \
        -format UDZO \
        "$DMG_PATH" >/dev/null
    # Clear local APFS checksum/quarantine xattrs attached by hdiutil.
    xattr -c "$DMG_PATH" 2>/dev/null || true
    if ! "$SCRIPT_DIR/check_pii.sh" --artifact "$DMG_PATH"; then
        rm -f "$DMG_PATH"
        exit 1
    fi
    echo "Built disk image: $DMG_PATH ($(du -h "$DMG_PATH" | awk '{print $1}'))"
fi
