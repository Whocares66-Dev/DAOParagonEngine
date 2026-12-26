#!/usr/bin/env bash
# Hardline PII & local-path leak checker for git commits, pushes, and build artifacts.
#
# Dynamically derives the local machine's username, home path, and account real-name
# tokens (never hardcoding any PII in this script) and enforces repo git identity
# (Whocares66-Dev <whocares66.dev@gmail.com>).
#
# Usage:
#   ./tools/check_pii.sh --staged                    Check git identity & staged changes (pre-commit hook)
#   ./tools/check_pii.sh --history [range]           Check commit metadata, messages & diffs (default: origin/master..HEAD)
#   ./tools/check_pii.sh --pre-push                  Check all commits being pushed (git pre-push hook stdin)
#   ./tools/check_pii.sh --artifact <path> [...]     Deep-scan binaries, .app bundles, directories, or .dmg images
#   ./tools/check_pii.sh --install-hooks             Install .git/hooks/{pre-commit,pre-push}

set -euo pipefail

EXPECTED_GIT_NAME="Whocares66-Dev"
EXPECTED_GIT_EMAIL="whocares66.dev@gmail.com"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

# Dynamically build list of local PII literals to forbid everywhere.
PII_LITERALS=()
add_literal() {
    local val="$1"
    [[ -n "$val" ]] || return 0
    # Ignore very short generic tokens (< 4 chars) to avoid noise.
    [[ "${#val}" -ge 4 ]] || return 0
    local existing
    for existing in "${PII_LITERALS[@]+"${PII_LITERALS[@]}"}"; do
        [[ "$existing" == "$val" ]] && return 0
    done
    PII_LITERALS+=("$val")
}

BUILD_USER="${USER:-$(id -un 2>/dev/null || true)}"
BUILD_HOME="${HOME:-}"
REAL_NAME="$(id -F 2>/dev/null || true)"

# A container's root account names nobody, and "root" is an ordinary word in a binary.
if [[ "$(id -u)" -ne 0 ]]; then
    add_literal "$BUILD_USER"
    add_literal "$BUILD_HOME"
fi
add_literal "$REAL_NAME"
if [[ -n "$REAL_NAME" ]]; then
    for tok in $REAL_NAME; do
        add_literal "$tok"
    done
fi

# Build grep -F argument array for all derived PII literals.
GREP_FIXED_ARGS=()
for lit in "${PII_LITERALS[@]+"${PII_LITERALS[@]}"}"; do
    GREP_FIXED_ARGS+=(-e "$lit")
done

# Generic absolute local-user path regex (catches /Users/<someone>/, /home/<someone>/, C:\Users\<someone>\).
# Allows common documentation placeholders (<user>, <you>, <username>, Shared, Public, Default, runner, build).
LOCAL_PATH_REGEX='(/(Users|home)/[A-Za-z0-9._-]+/|[A-Za-z]:\\Users\\[A-Za-z0-9._-]+\\)'
PLACEHOLDER_PATH_REGEX='(/(Users|home)/(Shared|Public|Default|user|username|runner|build|<[^>]+>)/|[A-Za-z]:\\Users\\(Public|Default|user|username|runner|build|<[^>]+>)\\)'

# The added lines of a unified diff on stdin. A diff that adds no line (a commit that only deletes) is not an error:
# grep's "no match" status (1) would otherwise fail the pipeline under pipefail and report a leak where there is none.
added_lines() {
    local status=0
    grep -E '^\+[^+]' || status=$?
    [[ "$status" -le 1 ]]
}

scan_stream() {
    local label="$1"
    local fail=0
    local tmp
    tmp="$(mktemp "${TMPDIR:-/tmp}/paragon-pii-scan.XXXXXX")"
    cat > "$tmp"

    if [[ "${#GREP_FIXED_ARGS[@]}" -gt 0 ]]; then
        local hits
        hits="$(grep -inF "${GREP_FIXED_ARGS[@]}" "$tmp" | head -n 15 || true)"
        if [[ -n "$hits" ]]; then
            echo "PII CHECK FAILED [$label]: matched local user/name/home:" >&2
            echo "$hits" >&2
            fail=1
        fi
    fi

    local path_hits
    path_hits="$(grep -En "$LOCAL_PATH_REGEX" "$tmp" | grep -Ev "$PLACEHOLDER_PATH_REGEX" | head -n 15 || true)"
    if [[ -n "$path_hits" ]]; then
        echo "PII CHECK FAILED [$label]: hardcoded local user path:" >&2
        echo "$path_hits" >&2
        fail=1
    fi

    rm -f "$tmp"
    return "$fail"
}

check_git_identity() {
    local name email
    name="${GIT_AUTHOR_NAME:-$(git -C "$REPO_ROOT" config user.name 2>/dev/null || true)}"
    email="${GIT_AUTHOR_EMAIL:-$(git -C "$REPO_ROOT" config user.email 2>/dev/null || true)}"
    local cname cemail
    cname="${GIT_COMMITTER_NAME:-$name}"
    cemail="${GIT_COMMITTER_EMAIL:-$email}"

    local fail=0
    if [[ "$name" != "$EXPECTED_GIT_NAME" || "$email" != "$EXPECTED_GIT_EMAIL" ]]; then
        echo "PII CHECK FAILED [git-identity]: author is '$name <$email>', expected '$EXPECTED_GIT_NAME <$EXPECTED_GIT_EMAIL>'" >&2
        fail=1
    fi
    if [[ "$cname" != "$EXPECTED_GIT_NAME" || "$cemail" != "$EXPECTED_GIT_EMAIL" ]]; then
        echo "PII CHECK FAILED [git-identity]: committer is '$cname <$cemail>', expected '$EXPECTED_GIT_NAME <$EXPECTED_GIT_EMAIL>'" >&2
        fail=1
    fi
    return "$fail"
}

check_staged() {
    local fail=0
    check_git_identity || fail=1

    # Check staged filenames.
    git -C "$REPO_ROOT" diff --cached --name-only | scan_stream "staged-filenames" || fail=1

    # Check added/modified lines in staged diff (ignore diff headers).
    git -C "$REPO_ROOT" diff --cached --no-color -U0 \
        | added_lines \
        | scan_stream "staged-diff" || fail=1

    if [[ "$fail" -eq 0 ]]; then
        echo "check_pii: staged changes and git identity are clean."
    fi
    return "$fail"
}

check_commit_range() {
    local range="$1"
    local fail=0
    local commits
    commits="$(git -C "$REPO_ROOT" rev-list "$range" 2>/dev/null || true)"
    [[ -n "$commits" ]] || return 0

    local sha an ae cn ce
    while IFS=$'\t' read -r sha an ae cn ce; do
        [[ -n "$sha" ]] || continue
        if [[ "$an" != "$EXPECTED_GIT_NAME" || "$ae" != "$EXPECTED_GIT_EMAIL" ]]; then
            echo "PII CHECK FAILED [commit $sha]: author is '$an <$ae>', expected '$EXPECTED_GIT_NAME <$EXPECTED_GIT_EMAIL>'" >&2
            fail=1
        fi
        if [[ "$cn" != "$EXPECTED_GIT_NAME" || "$ce" != "$EXPECTED_GIT_EMAIL" ]]; then
            echo "PII CHECK FAILED [commit $sha]: committer is '$cn <$ce>', expected '$EXPECTED_GIT_NAME <$EXPECTED_GIT_EMAIL>'" >&2
            fail=1
        fi
    done < <(git -C "$REPO_ROOT" log --format="%h%x09%an%x09%ae%x09%cn%x09%ce" "$range")

    git -C "$REPO_ROOT" log --format="%H %s%n%b" "$range" | scan_stream "commit-messages:$range" || fail=1
    git -C "$REPO_ROOT" log -p --no-color -U0 "$range" \
        | added_lines \
        | scan_stream "commit-diffs:$range" || fail=1

    return "$fail"
}

check_pre_push() {
    local fail=0
    local zero="0000000000000000000000000000000000000000"
    local local_ref local_sha remote_ref remote_sha
    local checked=0
    while read -r local_ref local_sha remote_ref remote_sha; do
        [[ -n "${local_sha:-}" ]] || continue
        [[ "$local_sha" == "$zero" ]] && continue
        checked=1
        if [[ "$remote_sha" == "$zero" ]]; then
            # New branch: check commits not on any existing remote-tracking ref.
            check_commit_range "${local_sha} --not --remotes" || fail=1
        else
            check_commit_range "${remote_sha}..${local_sha}" || fail=1
        fi
    done
    if [[ "$checked" -eq 0 ]]; then
        check_commit_range "origin/master..HEAD" || fail=1
    fi
    if [[ "$fail" -eq 0 ]]; then
        echo "check_pii: all pushed commits are clean."
    fi
    return "$fail"
}

scan_file() {
    local file="$1"
    local label="$2"
    local fail=0

    # Skip symlinks (e.g. /Applications inside a DMG).
    [[ -L "$file" ]] && return 0
    [[ -f "$file" ]] || return 0

    local ftype
    ftype="$(file -b "$file" 2>/dev/null || true)"
    if [[ "$ftype" == *"Mach-O"* || "$ftype" == *"ELF"* || "$ftype" == *"PE32"* || "$ftype" == *"archive"* ]]; then
        strings -a "$file" | scan_stream "strings:$label" || fail=1
        if command -v nm >/dev/null 2>&1; then
            (nm -pa "$file" 2>/dev/null || true) | scan_stream "symbols:$label" || fail=1
        fi
        if command -v otool >/dev/null 2>&1 && [[ "$ftype" == *"Mach-O"* ]]; then
            # Line 1 of `otool -L` echoes the CLI path argument; lines 2+ are the binary's actual load commands.
            (otool -L "$file" 2>/dev/null | tail -n +2 || true) | scan_stream "dylibs:$label" || fail=1
        fi
    elif [[ "$ftype" == *"text"* || "$ftype" == *"XML"* || "$ftype" == *"JSON"* || "$ftype" == *"ASCII"* || "$ftype" == *"UTF-8"* ]]; then
        cat "$file" | scan_stream "text:$label" || fail=1
    else
        strings -a "$file" | scan_stream "binary:$label" || fail=1
    fi
    return "$fail"
}

scan_dir() {
    local dir="$1"
    local prefix="$2"
    local fail=0

    # Check extended attributes (quarantine/provenance/etc. can leak metadata).
    if command -v xattr >/dev/null 2>&1; then
        (xattr -lr "$dir" 2>/dev/null || true) | scan_stream "xattr:$prefix" || fail=1
    fi
    # Check codesign metadata if this is an .app bundle.
    if [[ "$dir" == *.app ]] && command -v codesign >/dev/null 2>&1; then
        # Exclude the Executable=<local path> line that codesign prints from the CLI argument.
        (codesign -dvvv "$dir" 2>&1 | grep -v '^Executable=' || true) | scan_stream "codesign:$prefix" || fail=1
    fi

    local entry rel
    while IFS= read -r -d '' entry; do
        rel="${entry#"$dir"/}"
        scan_file "$entry" "${prefix}/${rel}" || fail=1
    done < <(find "$dir" -type f -print0)

    return "$fail"
}

scan_artifact() {
    local target="$1"
    local fail=0
    if [[ ! -e "$target" ]]; then
        echo "PII CHECK FAILED: artifact not found: $target" >&2
        return 1
    fi

    local base
    base="$(basename "$target")"

    if [[ -d "$target" ]]; then
        scan_dir "$target" "$base" || fail=1
    elif [[ "$target" == *.dmg ]]; then
        # 1. Scan raw compressed DMG bytes.
        strings -a "$target" | scan_stream "dmg-raw:$base" || fail=1
        # 2. Mount read-only and recursively scan every file inside.
        if command -v hdiutil >/dev/null 2>&1; then
            local mnt
            mnt="$(mktemp -d "${TMPDIR:-/tmp}/paragon-pii-dmg.XXXXXX")"
            if hdiutil attach -nobrowse -readonly -mountpoint "$mnt" "$target" >/dev/null; then
                scan_dir "$mnt" "$base" || fail=1
                hdiutil detach "$mnt" -force >/dev/null 2>&1 || true
            else
                echo "PII CHECK FAILED: could not mount $target for deep inspection" >&2
                fail=1
            fi
            rmdir "$mnt" 2>/dev/null || true
        fi
    else
        scan_file "$target" "$base" || fail=1
    fi

    if [[ "$fail" -eq 0 ]]; then
        echo "check_pii: artifact clean -> $target"
    fi
    return "$fail"
}

install_hooks() {
    local hooks_dir
    hooks_dir="$(git -C "$REPO_ROOT" rev-parse --git-path hooks)"
    mkdir -p "$hooks_dir"

    cat > "$hooks_dir/pre-commit" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
REPO_ROOT="$(git rev-parse --show-toplevel)"
exec "$REPO_ROOT/tools/check_pii.sh" --staged
EOF
    chmod +x "$hooks_dir/pre-commit"

    cat > "$hooks_dir/pre-push" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
REPO_ROOT="$(git rev-parse --show-toplevel)"
exec "$REPO_ROOT/tools/check_pii.sh" --pre-push
EOF
    chmod +x "$hooks_dir/pre-push"

    echo "Installed git hooks: $hooks_dir/pre-commit and $hooks_dir/pre-push"
}

if [[ $# -lt 1 ]]; then
    echo "Usage: $0 [--staged | --history [range] | --pre-push | --artifact <path>... | --install-hooks]" >&2
    exit 2
fi

case "$1" in
    --staged)
        check_staged
        ;;
    --history)
        shift
        range="${1:-origin/master..HEAD}"
        if check_commit_range "$range"; then
            echo "check_pii: commit history ($range) is clean."
        else
            exit 1
        fi
        ;;
    --pre-push)
        check_pre_push
        ;;
    --artifact)
        shift
        [[ $# -ge 1 ]] || { echo "error: --artifact requires at least one path" >&2; exit 2; }
        rc=0
        for p in "$@"; do
            scan_artifact "$p" || rc=1
        done
        exit "$rc"
        ;;
    --install-hooks)
        install_hooks
        ;;
    *)
        echo "error: unknown mode: $1" >&2
        exit 2
        ;;
esac
