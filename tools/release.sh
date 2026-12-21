#!/usr/bin/env bash
# Cut a release on macOS: verify checks, build/package the release DMG (+ SHA-256),
# tag v<version>, push master + tag atomically, and create (or upload to) a GitHub release.
#
# Mirrors DAOLib's and DAOElgaraShaders' tools/release.ps1 (see dev/RELEASING.md):
#   ./tools/release.sh --dry-run --draft   Inspect what would happen without changing anything
#   ./tools/release.sh --draft             Cut tag v<version> + draft GitHub release with macOS DMG
#   ./tools/release.sh --upload-only       Build macOS DMG at existing tag v<version> and upload to it
#   ./tools/release.sh                     Cut and publish release v<version> immediately

set -euo pipefail

usage() {
    cat <<'EOF'
Usage: ./tools/release.sh [options]

Options:
  --dry-run      Validate everything and print steps; builds, tags, and pushes nothing
  --draft        Create the GitHub release as a draft (recommended for multi-platform releases)
  --upload-only  Build & upload the macOS DMG to an already-created v<version> GitHub release
  --skip-tests   Skip `cargo test --workspace` (not recommended; use only if just run on HEAD)
  --force        Skip clean-tree and origin/master ancestry checks (not master/tag/PII checks)
  -h, --help     Show this help
EOF
}

DRY_RUN=0
DRAFT=0
UPLOAD_ONLY=0
SKIP_TESTS=0
FORCE=0

while [[ $# -gt 0 ]]; do
    case "$1" in
        --dry-run)     DRY_RUN=1; shift ;;
        --draft)       DRAFT=1; shift ;;
        --upload-only) UPLOAD_ONLY=1; shift ;;
        --skip-tests)  SKIP_TESTS=1; shift ;;
        --force)       FORCE=1; shift ;;
        -h|--help)     usage; exit 0 ;;
        *)
            echo "error: unknown option: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "error: tools/release.sh is for macOS (use tools/release.ps1 on Windows)." >&2
    exit 1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

# --- resolve GitHub owner/repo from origin ----------------------------------

REMOTE_URL="$(git -C "$REPO_ROOT" remote get-url origin)"
GITHUB_REPO="$(printf '%s\n' "$REMOTE_URL" | sed -E 's#\.git$##; s#^.*[:/]([^:/]+/[^/]+)$#\1#')"
if [[ -z "$GITHUB_REPO" || "$GITHUB_REPO" == "$REMOTE_URL" ]]; then
    echo "error: cannot extract owner/repo from origin remote: $REMOTE_URL" >&2
    exit 1
fi

# --- version & changelog ----------------------------------------------------

VERSION="$(awk -F'"' '/^version = "/ { print $2; exit }' "$REPO_ROOT/Cargo.toml")"
if [[ ! "$VERSION" =~ ^([0-9]+)\.([0-9]+)\.([0-9]+)$ ]]; then
    echo "error: Cargo.toml workspace version is not semver x.y.z: '$VERSION'" >&2
    exit 1
fi
MAJOR="${BASH_REMATCH[1]}"
TAG="v${VERSION}"
ARCH="$(uname -m)"
PRERELEASE=0
[[ "$MAJOR" -eq 0 ]] && PRERELEASE=1

CHANGELOG="$REPO_ROOT/CHANGELOG.md"
if [[ ! -f "$CHANGELOG" ]]; then
    echo "error: CHANGELOG.md is missing." >&2
    exit 1
fi

NOTES="$(python3 - "$CHANGELOG" "$VERSION" <<'PY'
import re, sys
text = open(sys.argv[1], encoding="utf-8").read()
ver = re.escape(sys.argv[2])
m = re.search(rf"(?ms)^## {ver}\s*\r?\n(?P<notes>.*?)(?=^## |\Z)", text)
if not m or not m.group("notes").strip():
    sys.exit(1)
print(m.group("notes").strip())
PY
)" || {
    echo "error: CHANGELOG.md needs a non-empty '## $VERSION' section before release." >&2
    exit 1
}

# --- branch, cleanliness, ancestry, and tag checks --------------------------

BRANCH="$(git -C "$REPO_ROOT" rev-parse --abbrev-ref HEAD)"
if [[ "$UPLOAD_ONLY" -eq 0 && "$BRANCH" != "master" ]]; then
    echo "error: on branch '$BRANCH'. A release is cut from master." >&2
    exit 1
fi

if [[ "$FORCE" -eq 0 ]]; then
    DIRTY="$(git -C "$REPO_ROOT" status --porcelain --untracked-files=no)"
    if [[ -n "$DIRTY" ]]; then
        echo "error: working tree has tracked changes:" >&2
        printf '%s\n' "$DIRTY" >&2
        exit 1
    fi
    git -C "$REPO_ROOT" fetch --quiet --tags origin
    if [[ "$UPLOAD_ONLY" -eq 0 ]]; then
        UPSTREAM="$(git -C "$REPO_ROOT" rev-parse origin/master)"
        if ! git -C "$REPO_ROOT" merge-base --is-ancestor "$UPSTREAM" HEAD; then
            echo "error: origin/master is not an ancestor of master. Fetch and merge first (or pass --force)." >&2
            exit 1
        fi
    fi
fi

# Verify tag state (absent for a fresh cut; present and matching HEAD for --upload-only).
LOCAL_TAG="$(git -C "$REPO_ROOT" tag --list "$TAG")"
REMOTE_TAG_STATUS=0
git -C "$REPO_ROOT" ls-remote --exit-code --tags origin "refs/tags/$TAG" >/dev/null 2>&1 || REMOTE_TAG_STATUS=$?

if [[ "$UPLOAD_ONLY" -eq 1 ]]; then
    if [[ "$REMOTE_TAG_STATUS" -ne 0 ]]; then
        echo "error: --upload-only requires tag $TAG to exist on origin." >&2
        exit 1
    fi
    if [[ -n "$LOCAL_TAG" ]]; then
        TAG_COMMIT="$(git -C "$REPO_ROOT" rev-parse "${TAG}^{commit}")"
        HEAD_COMMIT="$(git -C "$REPO_ROOT" rev-parse HEAD)"
        if [[ "$TAG_COMMIT" != "$HEAD_COMMIT" ]]; then
            echo "error: HEAD ($HEAD_COMMIT) does not match tag $TAG ($TAG_COMMIT). Check out $TAG first." >&2
            exit 1
        fi
    fi
else
    if [[ -n "$LOCAL_TAG" ]]; then
        echo "error: tag $TAG already exists locally." >&2
        exit 1
    fi
    if [[ "$REMOTE_TAG_STATUS" -eq 0 ]]; then
        echo "error: tag $TAG already exists on origin." >&2
        exit 1
    elif [[ "$REMOTE_TAG_STATUS" -ne 2 ]]; then
        echo "error: could not check whether tag $TAG exists on origin." >&2
        exit 1
    fi
fi

# Verify gh CLI availability/auth (warn on --dry-run, fail otherwise).
GH_PROBLEM=""
if ! command -v gh >/dev/null 2>&1; then
    GH_PROBLEM="The GitHub CLI (gh) is not installed: https://cli.github.com"
elif ! gh auth status >/dev/null 2>&1; then
    GH_PROBLEM="gh is not logged in. Run: gh auth login"
fi
if [[ -n "$GH_PROBLEM" ]]; then
    if [[ "$DRY_RUN" -eq 0 ]]; then
        echo "error: $GH_PROBLEM" >&2
        exit 1
    fi
    echo "warning: $GH_PROBLEM" >&2
fi

DMG_PATH="$REPO_ROOT/dist/DAOParagon-${VERSION}-macos-${ARCH}.dmg"
SHA_PATH="${DMG_PATH}.sha256"
NOTES_FILE="$REPO_ROOT/target/release-notes-${VERSION}.md"

echo "release $GITHUB_REPO  $VERSION  (tag $TAG, macos-$ARCH)"
[[ "$PRERELEASE" -eq 1 ]] && echo "  marked prerelease (0.x)"
[[ "$DRAFT" -eq 1 ]] && echo "  draft: published by hand"
[[ "$UPLOAD_ONLY" -eq 1 ]] && echo "  upload-only: attaching macOS artifacts to existing release $TAG"
if [[ -n "${MACOS_SIGN_IDENTITY:-}" ]]; then
    echo "  signing: Developer ID ($MACOS_SIGN_IDENTITY)"
    [[ -n "${MACOS_NOTARY_PROFILE:-}" ]] && echo "  notarization: enabled (profile $MACOS_NOTARY_PROFILE)"
else
    echo "  signing: ad-hoc (Gatekeeper warning on first run; set MACOS_SIGN_IDENTITY for Developer ID)"
fi

if [[ "$DRY_RUN" -eq 1 ]]; then
    echo ""
    echo "--dry-run: stopping here. Would execute:"
    echo "  - ./tools/check_pii.sh --history origin/master..HEAD"
    echo "  - python3 tools/check_ports.py"
    echo "  - ./tools/build_wasm_mod.sh --all"
    [[ "$SKIP_TESTS" -eq 0 ]] && echo "  - cargo test --workspace (+ bundled WASM mod crate tests)"
    echo "  - ./tools/package_macos.sh --release -> $DMG_PATH (+ .sha256)"
    if [[ "$UPLOAD_ONLY" -eq 1 ]]; then
        echo "  - gh release upload $TAG --repo $GITHUB_REPO --clobber $DMG_PATH $SHA_PATH"
    else
        echo "  - git tag -a $TAG -m \"DAOParagon $VERSION\""
        echo "  - git push --atomic origin HEAD $TAG"
        echo "  - gh release create $TAG --repo $GITHUB_REPO (notes from CHANGELOG.md ## $VERSION, attaching DMG + SHA-256)"
    fi
    exit 0
fi

# --- prove checks, tests, and package succeed before tagging/pushing --------

"$SCRIPT_DIR/check_pii.sh" --history origin/master..HEAD
python3 "$SCRIPT_DIR/check_ports.py"
"$SCRIPT_DIR/build_wasm_mod.sh" --all

if [[ "$SKIP_TESTS" -eq 0 ]]; then
    (cd "$REPO_ROOT" && cargo test --workspace)
    for mod_manifest in "$REPO_ROOT"/mods/*/Cargo.toml; do
        [[ -f "$mod_manifest" ]] && cargo test --manifest-path "$mod_manifest"
    done
fi

"$SCRIPT_DIR/package_macos.sh" --release
if [[ ! -f "$DMG_PATH" || ! -f "$SHA_PATH" ]]; then
    echo "error: packaging did not produce $DMG_PATH and $SHA_PATH." >&2
    exit 1
fi

# --- tag / push / GitHub release --------------------------------------------

if [[ "$UPLOAD_ONLY" -eq 1 ]]; then
    gh release upload "$TAG" --repo "$GITHUB_REPO" --clobber "$DMG_PATH" "$SHA_PATH"
    echo "Uploaded macOS release artifacts to $TAG: https://github.com/$GITHUB_REPO/releases/tag/$TAG"
    exit 0
fi

mkdir -p "$(dirname "$NOTES_FILE")"
printf '%s\n' "$NOTES" > "$NOTES_FILE"

git -C "$REPO_ROOT" tag -a "$TAG" -m "DAOParagon $VERSION"
git -C "$REPO_ROOT" push --quiet --atomic origin HEAD "$TAG"

GH_ARGS=(release create "$TAG" --repo "$GITHUB_REPO" --title "DAOParagon $VERSION" --notes-file "$NOTES_FILE" --verify-tag)
[[ "$PRERELEASE" -eq 1 ]] && GH_ARGS+=(--prerelease)
[[ "$DRAFT" -eq 1 ]] && GH_ARGS+=(--draft)
GH_ARGS+=("$DMG_PATH" "$SHA_PATH")

if ! gh "${GH_ARGS[@]}"; then
    echo "error: tag and push succeeded, but 'gh release create' failed. Re-run manually with --notes-file $NOTES_FILE $DMG_PATH $SHA_PATH (dev/RELEASING.md)." >&2
    exit 1
fi

echo "Released DAOParagon $VERSION -> https://github.com/$GITHUB_REPO/releases/tag/$TAG"
