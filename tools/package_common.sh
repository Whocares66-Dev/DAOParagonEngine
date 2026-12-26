# What tools/package_macos.sh and tools/package_linux.sh share. Sourced by both, with SCRIPT_DIR and REPO_ROOT set.

VERSION="$(awk -F'"' '/^version = "/ { print $2; exit }' "$REPO_ROOT/Cargo.toml")"
VERSION="${VERSION:-0.1.0}"
GIT_HASH="$(git -C "$REPO_ROOT" rev-parse --short HEAD 2>/dev/null || echo "$VERSION")"
if ! git -C "$REPO_ROOT" diff --quiet HEAD -- 2>/dev/null; then
    GIT_HASH="${GIT_HASH}-dirty"
fi

# Build the game, the launcher and the bundled mods, with local paths scrubbed from them.
build_release() {
    echo "Building release binaries (paragon + paragon-launcher) with scrubbed paths..."
    local remap="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=${REPO_ROOT}=/paragon --remap-path-prefix=${HOME}=/build"
    (
        cd "$REPO_ROOT"
        export CARGO_INCREMENTAL=0 RUSTFLAGS="${RUSTFLAGS:+${RUSTFLAGS} }${remap}"
        cargo build --release -p paragon
        cargo build --release -p paragon-launcher
    )
    echo "Building bundled WASM mods with scrubbed paths..."
    (cd "$REPO_ROOT" && "$SCRIPT_DIR/build_wasm_mod.sh" --all)
}

# Copy Paragon's licence and those of the libraries it links statically into a target directory.
stage_licenses() {
    local dst="$1" notice found
    mkdir -p "$dst"
    cp "$REPO_ROOT/LICENSE" "$REPO_ROOT/THIRD-PARTY-NOTICES.md" "$dst/"
    for notice in PhysX-Apache-2.0.txt FFmpeg-LGPL-2.1.txt SDL3-Zlib.txt; do
        found="$(find "$REPO_ROOT/../native-build" -maxdepth 3 -path "*/licenses/$notice" -print -quit)"
        if [[ -z "$found" ]]; then
            echo "error: $notice not found under $REPO_ROOT/../native-build" >&2
            exit 1
        fi
        cp "$found" "$dst/$notice"
    done
}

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
