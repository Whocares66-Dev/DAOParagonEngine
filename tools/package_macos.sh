#!/usr/bin/env bash
# Packages Paragon into two separate self-contained macOS app bundles —
# DAOParagon.app (the game itself, launched directly) and DAOParagonLauncher.app
# (optional configuration launcher) — plus a compressed
# DAOParagon-<hash>-macos-<arch>.dmg disk image.
#
# `paragon` statically links PhysX and LGPL Bink-only FFmpeg, while
# `paragon-launcher` is a lightweight standalone GUI binary; neither bundle
# requires any Homebrew runtime dylibs.
#
# Usage:
#   ./tools/package_macos.sh [--out <dir>] [--release] [--version <label>] [--no-build] [--app-only]
#
# Optional codesigning / notarization environment variables:
#   MACOS_SIGN_IDENTITY   Developer ID Application identity (defaults to ad-hoc `-`)
#   MACOS_NOTARY_PROFILE  Keychain profile for `xcrun notarytool submit` (requires MACOS_SIGN_IDENTITY)

set -euo pipefail

usage() {
    cat <<'EOF'
Usage: ./tools/package_macos.sh [options]

Options:
  --out <dir>        Output directory (default: <repo>/target/macos, or <repo>/dist with --release)
  --release          Release mode: output to <repo>/dist and name DMG with Cargo.toml version
  --version <label>  Override version label used in the DMG filename
  --no-build         Reuse existing target/release/{paragon,paragon-launcher} binaries
  --app-only         Create .app bundles only (skip creating the .dmg)
  -h, --help         Show this help
EOF
}

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

OUT_DIR=""
RELEASE_MODE=0
VERSION_LABEL=""
DO_BUILD=1
MAKE_DMG=1

while [[ $# -gt 0 ]]; do
    case "$1" in
        --out)
            [[ $# -ge 2 ]] || { echo "error: --out requires a directory argument" >&2; exit 2; }
            OUT_DIR="$2"
            shift 2
            ;;
        --release)
            RELEASE_MODE=1
            shift
            ;;
        --version)
            [[ $# -ge 2 ]] || { echo "error: --version requires a label argument" >&2; exit 2; }
            VERSION_LABEL="$2"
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

if [[ -z "$OUT_DIR" ]]; then
    if [[ "$RELEASE_MODE" -eq 1 ]]; then
        OUT_DIR="$REPO_ROOT/dist"
    else
        OUT_DIR="$REPO_ROOT/target/macos"
    fi
fi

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
        cargo build --release -p paragon && \
        CARGO_INCREMENTAL=0 \
        RUSTFLAGS="${RUSTFLAGS:+${RUSTFLAGS} }${REMAP_FLAGS}" \
        cargo build --release -p paragon-launcher
    )
    echo "Building bundled WASM mods with scrubbed paths..."
    "$SCRIPT_DIR/build_wasm_mod.sh" --all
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

NATIVE_BUILD_DIR="$(cd "$REPO_ROOT/.." && pwd)/native-build"

# Copy runtime files for built-in mods (`mods/*` containing `modinfo.json`) into a target `mods/` dir.
stage_bundled_mods() {
    local dest_mods_dir="$1"
    local mods_src="$REPO_ROOT/mods"
    [[ -d "$mods_src" ]] || return 0
    for mod_dir in "$mods_src"/*; do
        [[ -d "$mod_dir" && -f "$mod_dir/modinfo.json" ]] || continue
        local mod_id
        mod_id="$(basename "$mod_dir")"
        local dst="$dest_mods_dir/$mod_id"
        mkdir -p "$dst"
        cp "$mod_dir/modinfo.json" "$dst/modinfo.json"
        local wasm_count=0
        for wasm_file in "$mod_dir"/*.wasm; do
            if [[ -f "$wasm_file" ]]; then
                cp "$wasm_file" "$dst/$(basename "$wasm_file")"
                wasm_count=$((wasm_count + 1))
            fi
        done
        if [[ -f "$mod_dir/Cargo.toml" && "$wasm_count" -eq 0 ]]; then
            echo "error: missing compiled .wasm for mod '$mod_id' (run without --no-build or run ./tools/build_wasm_mod.sh --all)" >&2
            exit 1
        fi
        local img_rel
        img_rel="$(awk -F'"' '/"image"[[:space:]]*:/ { print $4; exit }' "$mod_dir/modinfo.json" || true)"
        if [[ -n "$img_rel" && -f "$mod_dir/$img_rel" ]]; then
            mkdir -p "$dst/$(dirname "$img_rel")"
            cp "$mod_dir/$img_rel" "$dst/$img_rel"
        fi
        if [[ -d "$mod_dir/override" ]]; then
            cp -R "$mod_dir/override" "$dst/override"
        fi
        if [[ -d "$mod_dir/translations" ]]; then
            cp -R "$mod_dir/translations" "$dst/translations"
        fi
    done
}

# Build an .app bundle from an executable, icon source, and plist identity.
# Args: <app_dir> <bin_path> <exec_name> <bundle_id> <bundle_name> <display_name> <icon_src> <crop_side_or_0> <bundle_mods_0_or_1>
build_app_bundle() {
    local app_dir="$1"
    local bin_path="$2"
    local exec_name="$3"
    local bundle_id="$4"
    local bundle_name="$5"
    local display_name="$6"
    local icon_src="$7"
    local crop_side="$8"
    local bundle_mods="$9"

    rm -rf "$app_dir"
    mkdir -p \
        "$app_dir/Contents/MacOS" \
        "$app_dir/Contents/Resources" \
        "$app_dir/Contents/Resources/Licenses"

    cp "$bin_path" "$app_dir/Contents/MacOS/$exec_name"
    chmod +x "$app_dir/Contents/MacOS/$exec_name"
    strip -x "$app_dir/Contents/MacOS/$exec_name"

    local icon_plist_entry=""
    if [[ -f "$icon_src" ]] && command -v sips >/dev/null 2>&1 && command -v iconutil >/dev/null 2>&1; then
        local icon_tmp iconset square
        icon_tmp="$(mktemp -d "${TMPDIR:-/tmp}/paragon-icon.XXXXXX")"
        iconset="$icon_tmp/AppIcon.iconset"
        square="$icon_tmp/square.png"
        mkdir -p "$iconset"
        if [[ "$crop_side" -gt 0 ]]; then
            sips -c "$crop_side" "$crop_side" "$icon_src" --out "$square" >/dev/null
        else
            cp "$icon_src" "$square"
        fi
        # Generate Retina 1x/2x sizes up to 512px (no upscaling past the 512px source).
        for sz in 16 32 128 256; do
            local sz2=$((sz * 2))
            sips -z "$sz" "$sz" "$square" --out "$iconset/icon_${sz}x${sz}.png" >/dev/null
            sips -z "$sz2" "$sz2" "$square" --out "$iconset/icon_${sz}x${sz}@2x.png" >/dev/null
        done
        sips -z 512 512 "$square" --out "$iconset/icon_512x512.png" >/dev/null
        iconutil -c icns "$iconset" -o "$app_dir/Contents/Resources/AppIcon.icns"
        rm -rf "$icon_tmp"
        icon_plist_entry="    <key>CFBundleIconFile</key>
    <string>AppIcon</string>"
    fi

    for notice_file in LICENSE THIRD-PARTY-NOTICES.md; do
        if [[ -f "$REPO_ROOT/$notice_file" ]]; then
            cp "$REPO_ROOT/$notice_file" "$app_dir/Contents/Resources/Licenses/$notice_file"
        fi
    done

    # Include third-party static library notices if built into ../native-build.
    if [[ -d "$NATIVE_BUILD_DIR" ]]; then
        for notice in PhysX-Apache-2.0.txt FFmpeg-LGPL-2.1.txt; do
            local found
            found="$(find "$NATIVE_BUILD_DIR" -maxdepth 3 -path "*/licenses/$notice" -print -quit 2>/dev/null || true)"
            if [[ -n "$found" ]]; then
                cp "$found" "$app_dir/Contents/Resources/Licenses/$notice"
            fi
        done
    fi

    cat > "$app_dir/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>${display_name}</string>
    <key>CFBundleExecutable</key>
    <string>${exec_name}</string>
    <key>CFBundleIdentifier</key>
    <string>${bundle_id}</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>${bundle_name}</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${GIT_HASH}</string>
${icon_plist_entry}
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <false/>
</dict>
</plist>
EOF

    if [[ "$bundle_mods" -eq 1 ]]; then
        stage_bundled_mods "$app_dir/Contents/Resources/mods"
    fi

    if [[ -n "${MACOS_SIGN_IDENTITY:-}" ]]; then
        echo "Developer ID signing $app_dir with $MACOS_SIGN_IDENTITY..."
        codesign --force --deep --options runtime --timestamp --sign "$MACOS_SIGN_IDENTITY" "$app_dir"
    else
        echo "Ad-hoc signing $app_dir..."
        codesign --force --deep --sign - "$app_dir"
    fi

    # Hardline PII & local-path audit of the signed app bundle before creating the DMG.
    "$SCRIPT_DIR/check_pii.sh" --artifact "$app_dir"

    echo "Built app bundle: $app_dir"
}

APP_DIR="$OUT_DIR/DAOParagon.app"
LAUNCHER_APP_DIR="$OUT_DIR/DAOParagonLauncher.app"

build_app_bundle \
    "$APP_DIR" \
    "$GAME_BIN" \
    "paragon" \
    "dev.whocares66.paragon" \
    "DAOParagon" \
    "DAOParagon" \
    "$REPO_ROOT/crates/paragon/assets/paragon_icon.png" \
    0 \
    1

build_app_bundle \
    "$LAUNCHER_APP_DIR" \
    "$LAUNCHER_BIN" \
    "paragon-launcher" \
    "dev.whocares66.paragon-launcher" \
    "DAOParagonLauncher" \
    "DAOParagonLauncher" \
    "$REPO_ROOT/crates/paragon-launcher/assets/orzammar.png" \
    700 \
    0

if [[ "$MAKE_DMG" -eq 1 ]]; then
    if [[ -n "$VERSION_LABEL" ]]; then
        DMG_LABEL="$VERSION_LABEL"
    elif [[ "$RELEASE_MODE" -eq 1 ]]; then
        DMG_LABEL="$VERSION"
    else
        DMG_LABEL="$GIT_HASH"
    fi
    DMG_PATH="$OUT_DIR/DAOParagon-${DMG_LABEL}-macos-${ARCH}.dmg"
    DMG_STAGE="$(mktemp -d "${TMPDIR:-/tmp}/paragon-dmg.XXXXXX")"
    trap 'rm -rf "$DMG_STAGE"' EXIT
    cp -R "$APP_DIR" "$DMG_STAGE/DAOParagon.app"
    cp -R "$LAUNCHER_APP_DIR" "$DMG_STAGE/DAOParagonLauncher.app"
    ln -s /Applications "$DMG_STAGE/Applications"
    rm -f "$DMG_PATH" "${DMG_PATH}.sha256"
    echo "Creating disk image: $DMG_PATH..."
    hdiutil create \
        -volname "DAOParagon" \
        -srcfolder "$DMG_STAGE" \
        -ov \
        -format UDZO \
        "$DMG_PATH" >/dev/null
    if [[ -n "${MACOS_SIGN_IDENTITY:-}" ]]; then
        echo "Signing disk image with $MACOS_SIGN_IDENTITY..."
        codesign --force --timestamp --sign "$MACOS_SIGN_IDENTITY" "$DMG_PATH"
        if [[ -n "${MACOS_NOTARY_PROFILE:-}" ]]; then
            echo "Submitting disk image for Apple notarization (profile: $MACOS_NOTARY_PROFILE)..."
            xcrun notarytool submit "$DMG_PATH" --keychain-profile "$MACOS_NOTARY_PROFILE" --wait
            xcrun stapler staple "$DMG_PATH"
        fi
    fi
    # Clear local APFS checksum/quarantine xattrs attached by hdiutil.
    xattr -c "$DMG_PATH" 2>/dev/null || true
    if ! "$SCRIPT_DIR/check_pii.sh" --artifact "$DMG_PATH"; then
        rm -f "$DMG_PATH"
        exit 1
    fi
    (cd "$OUT_DIR" && shasum -a 256 "$(basename "$DMG_PATH")" > "$(basename "$DMG_PATH").sha256")
    echo "Built disk image: $DMG_PATH ($(du -h "$DMG_PATH" | awk '{print $1}'))"
    echo "SHA-256: $(cat "${DMG_PATH}.sha256")"
fi
