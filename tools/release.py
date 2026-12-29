#!/usr/bin/env python3
"""Cut or upload a DAOParagonEngine release on Windows, macOS, or Linux.

Verifies checks (PII history, port audits, workspace & mod tests), builds and packages the
platform release archive (+ SHA-256) via `tools/package.py`, tags `v<version>`,
pushes `master` + tag atomically, and creates (or uploads to) the GitHub release.

Usage:
  python3 tools/release.py --dry-run --draft   Inspect what would happen without changing anything
  python3 tools/release.py --draft             Cut tag v<version> + draft GitHub release
  python3 tools/release.py --upload-only       Build & upload artifact to existing v<version> release
  python3 tools/release.py                     Cut and publish release v<version> immediately
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Sequence

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import build_wasm_mod  # noqa: E402
import check_pii  # noqa: E402
import package  # noqa: E402

GITHUB_REMOTE_RE = re.compile(r"[:/]([^:/]+/[^/]+?)(?:\.git)?$")
SEMVER_RE = re.compile(r"^([0-9]+)\.([0-9]+)\.([0-9]+)$")


def parse_github_repo(remote_url: str) -> str:
    m = GITHUB_REMOTE_RE.search(remote_url.strip())
    if not m:
        raise SystemExit(f"error: cannot extract owner/repo from origin remote: {remote_url}")
    return m.group(1)


def extract_changelog_notes(changelog_text: str, version: str) -> str:
    pattern = re.compile(rf"(?ms)^## {re.escape(version)}\s*\r?\n(?P<notes>.*?)(?=^## |\Z)")
    m = pattern.search(changelog_text)
    if not m or not m.group("notes").strip():
        raise SystemExit(f"error: CHANGELOG.md needs a non-empty '## {version}' section before release.")
    return m.group("notes").strip()


def parse_args(argv: Sequence[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Cut or upload a DAOParagonEngine release (Windows, macOS, Linux)."
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Validate everything and print steps; builds, tags, and pushes nothing",
    )
    parser.add_argument(
        "--draft",
        action="store_true",
        help="Create the GitHub release as a draft (recommended for multi-platform releases)",
    )
    parser.add_argument(
        "--upload-only",
        action="store_true",
        help="Build & upload this platform's archive to an already-created v<version> GitHub release",
    )
    parser.add_argument(
        "--skip-tests",
        action="store_true",
        help="Skip `cargo test --workspace` and mod crate tests (use only if just run on HEAD)",
    )
    parser.add_argument(
        "--force",
        action="store_true",
        help="Skip clean-tree and origin/master ancestry checks (not master/tag/PII checks)",
    )
    return parser.parse_args(argv)


def main(argv: Sequence[str] | None = None) -> int:
    args = parse_args(argv)
    root = check_pii.repo_root()
    os_name, _, pkg_arch = package.detect_platform()

    # --- resolve GitHub owner/repo from origin ---
    remote_url = check_pii.git(root, "remote", "get-url", "origin", check=True).stdout.strip()
    github_repo = parse_github_repo(remote_url)

    # --- version & changelog ---
    version = package.read_workspace_version(root)
    m = SEMVER_RE.match(version)
    if not m:
        raise SystemExit(f"error: Cargo.toml workspace version is not semver x.y.z: '{version}'")
    major = int(m.group(1))
    tag = f"v{version}"
    prerelease = major == 0

    changelog_path = root / "CHANGELOG.md"
    if not changelog_path.is_file():
        raise SystemExit("error: CHANGELOG.md is missing.")
    notes = extract_changelog_notes(changelog_path.read_text(encoding="utf-8"), version)

    # --- branch, cleanliness, ancestry, and tag checks ---
    branch = check_pii.git(root, "rev-parse", "--abbrev-ref", "HEAD", check=True).stdout.strip()
    if not args.upload_only and branch != "master":
        raise SystemExit(f"error: on branch '{branch}'. A release is cut from master.")

    if not args.force:
        dirty = check_pii.git(root, "status", "--porcelain", "--untracked-files=no", check=True).stdout.strip()
        if dirty:
            raise SystemExit(f"error: working tree has tracked changes:\n{dirty}")
        check_pii.git(root, "fetch", "--quiet", "--tags", "origin", check=True)
        if not args.upload_only:
            upstream = check_pii.git(root, "rev-parse", "origin/master", check=True).stdout.strip()
            if check_pii.git(root, "merge-base", "--is-ancestor", upstream, "HEAD").returncode != 0:
                raise SystemExit(
                    "error: origin/master is not an ancestor of master. Fetch and merge first (or pass --force)."
                )

    local_tag = check_pii.git(root, "tag", "--list", tag, check=True).stdout.strip()
    remote_tag_rc = check_pii.git(root, "ls-remote", "--exit-code", "--tags", "origin", f"refs/tags/{tag}").returncode

    if args.upload_only:
        if remote_tag_rc != 0:
            raise SystemExit(f"error: --upload-only requires tag {tag} to exist on origin.")
        if local_tag:
            tag_commit = check_pii.git(root, "rev-parse", f"{tag}^{{commit}}", check=True).stdout.strip()
            head_commit = check_pii.git(root, "rev-parse", "HEAD", check=True).stdout.strip()
            if tag_commit != head_commit:
                raise SystemExit(
                    f"error: HEAD ({head_commit}) does not match tag {tag} ({tag_commit}). Check out {tag} first."
                )
    else:
        if local_tag:
            raise SystemExit(f"error: tag {tag} already exists locally.")
        if remote_tag_rc == 0:
            raise SystemExit(f"error: tag {tag} already exists on origin.")
        if remote_tag_rc != 2:
            raise SystemExit(f"error: could not check whether tag {tag} exists on origin.")

    # --- gh CLI availability/auth ---
    gh_problem = ""
    if not shutil.which("gh"):
        gh_problem = "The GitHub CLI (gh) is not installed: https://cli.github.com"
    elif subprocess.run(["gh", "auth", "status"], capture_output=True).returncode != 0:
        gh_problem = "gh is not logged in. Run: gh auth login"
    if gh_problem:
        if not args.dry_run:
            raise SystemExit(f"error: {gh_problem}")
        print(f"warning: {gh_problem}", file=sys.stderr)

    artifact_path = root / "dist" / package.expected_artifact_name(os_name, version, pkg_arch)
    sha_path = Path(f"{artifact_path}.sha256")
    notes_file = root / "target" / f"release-notes-{version}.md"

    print(f"release {github_repo}  {version}  (tag {tag}, {os_name}-{pkg_arch})")
    if prerelease:
        print("  marked prerelease (0.x)")
    if args.draft:
        print("  draft: published by hand")
    if args.upload_only:
        print(f"  upload-only: attaching {os_name} artifacts to existing release {tag}")
    if os_name == "macos":
        sign_id = os.environ.get("MACOS_SIGN_IDENTITY", "")
        if sign_id:
            print(f"  signing: Developer ID ({sign_id})")
            notary = os.environ.get("MACOS_NOTARY_PROFILE", "")
            if notary:
                print(f"  notarization: enabled (profile {notary})")
        else:
            print("  signing: ad-hoc (Gatekeeper warning on first run; set MACOS_SIGN_IDENTITY for Developer ID)")

    if args.dry_run:
        print("\n--dry-run: stopping here. Would execute:")
        print("  - python3 tools/check_pii.py --history origin/master..HEAD")
        print("  - python3 tools/check_ports.py")
        print("  - python3 tools/build_wasm_mod.py --all")
        if not args.skip_tests:
            print("  - cargo test --workspace (+ bundled WASM mod crate tests)")
        print(f"  - python3 tools/package.py --version {version} -> {artifact_path} (+ .sha256)")
        if args.upload_only:
            print(f"  - gh release upload {tag} --repo {github_repo} --clobber {artifact_path} {sha_path}")
        else:
            print(f'  - git tag -a {tag} -m "DAOParagon {version}"')
            print(f"  - git push --atomic origin HEAD {tag}")
            print(
                f"  - gh release create {tag} --repo {github_repo} "
                f"(notes from CHANGELOG.md ## {version}, attaching archive + SHA-256)"
            )
        return 0

    # --- prove checks, tests, and package succeed before tagging/pushing ---
    scanner = check_pii.PiiScanner()
    if not check_pii.check_commit_range(root, ["origin/master..HEAD"], scanner):
        raise SystemExit("error: PII history check failed")

    res = subprocess.run([sys.executable, str(SCRIPT_DIR / "check_ports.py")], cwd=str(root))
    if res.returncode != 0:
        raise SystemExit("error: check_ports.py failed")

    build_wasm_mod.build_all_mods(root)

    if not args.skip_tests:
        package.run_cargo(root, os_name, ["test", "--workspace"], no_sccache=True)
        build_wasm_mod.test_all_mods(root)

    package.main(["--version", version])
    if not (artifact_path.is_file() and sha_path.is_file()):
        raise SystemExit(f"error: packaging did not produce {artifact_path} and {sha_path}.")

    # --- tag / push / GitHub release ---
    if args.upload_only:
        res = subprocess.run(
            ["gh", "release", "upload", tag, "--repo", github_repo, "--clobber", str(artifact_path), str(sha_path)]
        )
        if res.returncode != 0:
            raise SystemExit(f"error: gh release upload failed for {tag}.")
        print(f"Uploaded {os_name} release artifacts to {tag}: https://github.com/{github_repo}/releases/tag/{tag}")
        return 0

    notes_file.parent.mkdir(parents=True, exist_ok=True)
    notes_file.write_bytes(f"{notes}\n".encode("utf-8"))

    check_pii.git(root, "tag", "-a", tag, "-m", f"DAOParagon {version}", check=True)
    check_pii.git(root, "push", "--quiet", "--atomic", "origin", "HEAD", tag, check=True)

    gh_cmd = [
        "gh",
        "release",
        "create",
        tag,
        "--repo",
        github_repo,
        "--title",
        f"DAOParagon {version}",
        "--notes-file",
        str(notes_file),
        "--verify-tag",
    ]
    if prerelease:
        gh_cmd.append("--prerelease")
    if args.draft:
        gh_cmd.append("--draft")
    gh_cmd.extend([str(artifact_path), str(sha_path)])

    if subprocess.run(gh_cmd).returncode != 0:
        raise SystemExit(
            f"error: tag and push succeeded, but 'gh release create' failed. "
            f"Re-run manually with --notes-file {notes_file} {artifact_path} {sha_path} (dev/RELEASING.md)."
        )

    print(f"Released DAOParagon {version} -> https://github.com/{github_repo}/releases/tag/{tag}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
