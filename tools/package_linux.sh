#!/usr/bin/env bash
# Packages Paragon for Linux: dist/DAOParagon-<version>-linux-<arch>.tar.gz and its .sha256.
# The package needs at least the glibc of the system it is built on: a release is built on Ubuntu 22.04 (dev/RELEASING.md).
#
# Usage:
#   ./tools/package_linux.sh [--no-build]     --no-build packages the binaries already in target/release

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
source "$SCRIPT_DIR/package_common.sh"

if [[ "$(uname -s)" != "Linux" ]]; then
    echo "error: tools/package_linux.sh must be run on Linux." >&2
    exit 1
fi

case "${1:-}" in
    "") build_release ;;
    --no-build) ;;
    *) echo "usage: $0 [--no-build]" >&2; exit 2 ;;
esac

ARCH="$(uname -m)"
[[ "$ARCH" == x86_64 ]] && ARCH=x64
NAME="DAOParagon-${VERSION}-linux-${ARCH}"
OUT_DIR="$REPO_ROOT/dist"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
STAGE="$WORK/$NAME"
mkdir -p "$STAGE" "$OUT_DIR"

for bin in paragon paragon-launcher; do
    strip --strip-unneeded -o "$STAGE/$bin" "$REPO_ROOT/target/release/$bin"
done
stage_bundled_mods "$STAGE/mods"
stage_licenses "$STAGE/Licenses"
echo "DAOParagon $VERSION ($GIT_HASH)" > "$STAGE/VERSION.txt"

GLIBC="$(ldd --version | awk 'NR == 1 { print $NF }')"
cat > "$STAGE/README.txt" <<EOF
DAOParagonEngine $VERSION (Linux $ARCH)

Requirements:
  - A legally owned copy of Dragon Age: Origins (GOG, Steam or EA App)
  - 64-bit Linux with glibc $GLIBC or newer
  - A Vulkan-capable GPU and its driver

Running:
  - ./paragon starts the game. It finds the game in Steam's libraries,
    ~/Games/Heroic/Dragon Age Origins and ~/Games/Dragon Age Origins.
  - ./paragon-launcher chooses another game folder and changes display settings.

Saves and mods are in ~/Documents/BioWare/Dragon Age.

To send a log with a report:  ./paragon > paragon.log 2>&1

License and third-party attributions are in Licenses/.
Source and issues: https://github.com/Whocares66-Dev/DAOParagonEngine
EOF

"$SCRIPT_DIR/check_pii.sh" --artifact "$STAGE"

tar --owner=0 --group=0 --numeric-owner --sort=name -czf "$OUT_DIR/$NAME.tar.gz" -C "$WORK" "$NAME"
cd "$OUT_DIR"
sha256sum "$NAME.tar.gz" | tee "$NAME.tar.gz.sha256"
