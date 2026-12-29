#!/usr/bin/env python3
"""Hardline PII & local-path leak checker for git commits, pushes, and build artifacts.

Dynamically derives the local machine's username, home path, and account real-name
tokens (never hardcoding any PII in this script) and enforces repo git identity
(Whocares66-Dev <whocares66.dev@gmail.com>).

Runs identically on Windows, macOS, and Linux.

Usage:
  python3 tools/check_pii.py --staged                    Check git identity & staged changes
  python3 tools/check_pii.py --history [range]           Check commits (default: origin/master..HEAD)
  python3 tools/check_pii.py --pre-push                  Check commits being pushed (hook stdin)
  python3 tools/check_pii.py --artifact <path> [...]     Deep-scan binaries, dirs, .dmg, .tar.gz, .zip
  python3 tools/check_pii.py --install-hooks             Install .git/hooks/{pre-commit,pre-push}
"""

from __future__ import annotations

import getpass
import os
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path
from typing import Sequence

EXPECTED_GIT_NAME = "Whocares66-Dev"
EXPECTED_GIT_EMAIL = "whocares66.dev@gmail.com"

# Generic absolute local-user path regex (catches /Users/<someone>/, /home/<someone>/, C:\Users\<someone>\).
# Allows common documentation placeholders (<user>, <you>, <username>, Shared, Public, Default, runner, build).
LOCAL_PATH_PATTERN = r"(/(?:Users|home)/[A-Za-z0-9._-]+/|[A-Za-z]:\\Users\\[A-Za-z0-9._-]+\\)"
PLACEHOLDER_PATH_PATTERN = (
    r"(/(?:Users|home)/(?:Shared|Public|Default|user|username|runner|build|<[^>]+>)/|"
    r"[A-Za-z]:\\Users\\(?:Public|Default|user|username|runner|build|<[^>]+>)\\)"
)

LOCAL_PATH_RE = re.compile(LOCAL_PATH_PATTERN)
LOCAL_PATH_BYTES_RE = re.compile(LOCAL_PATH_PATTERN.encode("ascii"))
PLACEHOLDER_PATH_RE = re.compile(PLACEHOLDER_PATH_PATTERN)

UTF16_PATH_MARKERS = (
    "/Users/".encode("utf-16-le"),
    "/home/".encode("utf-16-le"),
    "\\Users\\".encode("utf-16-le"),
)

BINARY_MAGICS = (
    b"\x7fELF",
    b"\xfe\xed\xfa\xce",
    b"\xce\xfa\xed\xfe",
    b"\xfe\xed\xfa\xcf",
    b"\xcf\xfa\xed\xfe",
    b"\xca\xfe\xba\xbe",
    b"MZ",
    b"!<arch>\n",
)

MACHO_MAGICS = (
    b"\xfe\xed\xfa\xce",
    b"\xce\xfa\xed\xfe",
    b"\xfe\xed\xfa\xcf",
    b"\xcf\xfa\xed\xfe",
    b"\xca\xfe\xba\xbe",
)

MAX_REPORTED_HITS = 15


def repo_root() -> Path:
    return Path(__file__).resolve().parent.parent


def _add_literal(target: list[str], value: str) -> None:
    value = value.strip()
    if len(value) < 4:
        return
    if value not in target:
        target.append(value)


def _detect_real_name() -> str:
    if sys.platform == "darwin":
        try:
            res = subprocess.run(["id", "-F"], capture_output=True, text=True, check=False)
            if res.returncode == 0:
                return res.stdout.strip()
        except OSError:
            pass
    elif os.name == "posix":
        try:
            import pwd

            gecos = pwd.getpwuid(os.getuid()).pw_gecos.split(",", 1)[0].strip()
            if gecos.lower() != "root":
                return gecos
        except Exception:
            pass
    return ""


def collect_pii_literals() -> list[str]:
    literals: list[str] = []
    is_root = hasattr(os, "geteuid") and os.geteuid() == 0

    # A container's root account names nobody, and "root" is an ordinary word in a binary.
    if not is_root:
        user = os.environ.get("USER") or os.environ.get("USERNAME") or ""
        if not user:
            try:
                user = getpass.getuser()
            except Exception:
                user = ""
        _add_literal(literals, user)

        home = os.environ.get("HOME") or os.environ.get("USERPROFILE") or ""
        _add_literal(literals, home)
        if "\\" in home:
            _add_literal(literals, home.replace("\\", "/"))

    real_name = _detect_real_name()
    _add_literal(literals, real_name)
    for token in real_name.split():
        _add_literal(literals, token)

    return literals


def _printable_snippet_bytes(data: bytes, start: int, end: int, radius: int = 40) -> str:
    lo = max(0, start - radius)
    hi = min(len(data), end + radius)
    chunk = data[lo:hi]
    return "".join(chr(b) if 32 <= b < 127 else "." for b in chunk)


def _printable_snippet_utf16(data: bytes, start: int, end: int, radius: int = 40) -> str:
    lo = max(0, start - radius * 2)
    hi = min(len(data), end + radius * 2)
    if (lo - start) % 2:
        lo += 1
    decoded = data[lo:hi].decode("utf-16-le", errors="replace")
    return "".join(ch if 32 <= ord(ch) < 127 else "." for ch in decoded)


class PiiScanner:
    def __init__(self, literals: Sequence[str] | None = None) -> None:
        self.literals = list(collect_pii_literals() if literals is None else literals)
        if self.literals:
            utf8_alts = b"|".join(re.escape(lit.encode("utf-8")) for lit in self.literals)
            utf16_alts = b"|".join(re.escape(lit.encode("utf-16-le")) for lit in self.literals)
            text_alts = "|".join(re.escape(lit) for lit in self.literals)
            self._lit_utf8_re: re.Pattern[bytes] | None = re.compile(utf8_alts, re.IGNORECASE)
            self._lit_utf16_re: re.Pattern[bytes] | None = re.compile(utf16_alts, re.IGNORECASE)
            self._lit_text_re: re.Pattern[str] | None = re.compile(text_alts, re.IGNORECASE)
        else:
            self._lit_utf8_re = None
            self._lit_utf16_re = None
            self._lit_text_re = None

    def _report_hits(self, label: str, reason: str, hits: Sequence[str], indent: str = "") -> bool:
        if not hits:
            return True
        print(f"PII CHECK FAILED [{label}]: {reason}:", file=sys.stderr)
        for hit in hits:
            print(f"{indent}{hit}", file=sys.stderr)
        return False

    def scan_text(self, text: str, label: str) -> bool:
        ok = True
        lines = text.splitlines()

        if self._lit_text_re is not None:
            hits: list[str] = []
            for idx, line in enumerate(lines, 1):
                if self._lit_text_re.search(line):
                    hits.append(f"{idx}:{line}")
                    if len(hits) >= MAX_REPORTED_HITS:
                        break
            if not self._report_hits(label, "matched local user/name/home", hits):
                ok = False

        path_hits: list[str] = []
        for idx, line in enumerate(lines, 1):
            if LOCAL_PATH_RE.search(line) and not PLACEHOLDER_PATH_RE.search(line):
                path_hits.append(f"{idx}:{line}")
                if len(path_hits) >= MAX_REPORTED_HITS:
                    break
        if not self._report_hits(label, "hardcoded local user path", path_hits):
            ok = False

        return ok

    def scan_bytes(self, data: bytes, label: str) -> bool:
        ok = True

        if self._lit_utf8_re is not None:
            hits = [
                _printable_snippet_bytes(data, m.start(), m.end())
                for _, m in zip(range(MAX_REPORTED_HITS), self._lit_utf8_re.finditer(data))
            ]
            if not self._report_hits(label, "matched local user/name/home", hits, indent="  "):
                ok = False

        if self._lit_utf16_re is not None:
            hits16 = [
                _printable_snippet_utf16(data, m.start(), m.end())
                for _, m in zip(range(MAX_REPORTED_HITS), self._lit_utf16_re.finditer(data))
            ]
            if not self._report_hits(label, "matched UTF-16 local user/name/home", hits16, indent="  "):
                ok = False

        path_hits: list[str] = []
        for m in LOCAL_PATH_BYTES_RE.finditer(data):
            matched = m.group(0).decode("ascii", errors="ignore")
            if not PLACEHOLDER_PATH_RE.fullmatch(matched):
                path_hits.append(_printable_snippet_bytes(data, m.start(), m.end()))
                if len(path_hits) >= MAX_REPORTED_HITS:
                    break
        if not self._report_hits(label, "hardcoded local user path", path_hits, indent="  "):
            ok = False

        path_hits16: list[str] = []
        for marker in UTF16_PATH_MARKERS:
            pos = 0
            while len(path_hits16) < MAX_REPORTED_HITS:
                idx = data.find(marker, pos)
                if idx < 0:
                    break
                pos = idx + 2
                lo = max(0, idx - 6)
                hi = min(len(data), idx + 160)
                if (idx - lo) % 2:
                    lo += 1
                chunk = data[lo:hi].decode("utf-16-le", errors="ignore")
                for m in LOCAL_PATH_RE.finditer(chunk):
                    if not PLACEHOLDER_PATH_RE.fullmatch(m.group(0)):
                        path_hits16.append(_printable_snippet_utf16(data, idx, idx + len(marker)))
                        break
        if not self._report_hits(label, "hardcoded UTF-16 local user path", path_hits16, indent="  "):
            ok = False

        return ok

    def scan_file(self, path: Path, label: str) -> bool:
        if path.is_symlink() or not path.is_file():
            return True
        ok = True
        data = path.read_bytes()
        if not self.scan_bytes(data, f"content:{label}"):
            ok = False

        head = data[:8]
        if any(head.startswith(magic) for magic in BINARY_MAGICS):
            if shutil.which("nm"):
                res = subprocess.run(["nm", "-pa", str(path)], capture_output=True, text=True, errors="replace")
                if res.stdout and not self.scan_text(res.stdout, f"symbols:{label}"):
                    ok = False
            if any(head.startswith(magic) for magic in MACHO_MAGICS) and shutil.which("otool"):
                res = subprocess.run(["otool", "-L", str(path)], capture_output=True, text=True, errors="replace")
                # Line 1 echoes the CLI path argument; lines 2+ are the binary's load commands.
                lines = res.stdout.splitlines()[1:]
                if lines and not self.scan_text("\n".join(lines), f"dylibs:{label}"):
                    ok = False

        return ok

    def scan_dir(self, dir_path: Path, prefix: str) -> bool:
        ok = True
        if shutil.which("xattr"):
            res = subprocess.run(["xattr", "-lr", str(dir_path)], capture_output=True, text=True, errors="replace")
            if res.stdout and not self.scan_text(res.stdout, f"xattr:{prefix}"):
                ok = False
        if dir_path.name.endswith(".app") and shutil.which("codesign"):
            res = subprocess.run(
                ["codesign", "-dvvv", str(dir_path)], capture_output=True, text=True, errors="replace"
            )
            combined = "\n".join(
                line
                for line in (res.stdout + "\n" + res.stderr).splitlines()
                if not line.startswith("Executable=")
            )
            if combined.strip() and not self.scan_text(combined, f"codesign:{prefix}"):
                ok = False

        for root, dirs, files in os.walk(dir_path):
            dirs.sort()
            files.sort()
            root_path = Path(root)
            for name in files:
                entry = root_path / name
                rel = entry.relative_to(dir_path).as_posix()
                if not self.scan_file(entry, f"{prefix}/{rel}"):
                    ok = False
        return ok

    def scan_artifact(self, target: Path) -> bool:
        if not target.exists():
            print(f"PII CHECK FAILED: artifact not found: {target}", file=sys.stderr)
            return False

        ok = True
        base = target.name
        lower = base.lower()

        if target.is_dir():
            ok = self.scan_dir(target, base)
        elif lower.endswith(".dmg"):
            if not self.scan_bytes(target.read_bytes(), f"dmg-raw:{base}"):
                ok = False
            if shutil.which("hdiutil"):
                mnt = Path(tempfile.mkdtemp(prefix="paragon-pii-dmg-"))
                attached = False
                try:
                    res = subprocess.run(
                        ["hdiutil", "attach", "-nobrowse", "-readonly", "-mountpoint", str(mnt), str(target)],
                        capture_output=True,
                        text=True,
                    )
                    if res.returncode == 0:
                        attached = True
                        if not self.scan_dir(mnt, base):
                            ok = False
                    else:
                        print(f"PII CHECK FAILED: could not mount {target} for deep inspection", file=sys.stderr)
                        ok = False
                finally:
                    if attached:
                        subprocess.run(["hdiutil", "detach", str(mnt), "-force"], capture_output=True)
                    try:
                        mnt.rmdir()
                    except OSError:
                        pass
        elif lower.endswith(".tar.gz") or lower.endswith(".tgz"):
            if not self.scan_bytes(target.read_bytes(), f"tar-raw:{base}"):
                ok = False
            with tarfile.open(target, "r:gz") as tf:
                names = [m.name for m in tf.getmembers()]
                if names and not self.scan_text("\n".join(names), f"tar-names:{base}"):
                    ok = False
                for member in tf.getmembers():
                    if member.isfile():
                        fobj = tf.extractfile(member)
                        if fobj is not None and not self.scan_bytes(fobj.read(), f"{base}:{member.name}"):
                            ok = False
        elif lower.endswith(".zip"):
            if not self.scan_bytes(target.read_bytes(), f"zip-raw:{base}"):
                ok = False
            with zipfile.ZipFile(target, "r") as zf:
                names = zf.namelist()
                if names and not self.scan_text("\n".join(names), f"zip-names:{base}"):
                    ok = False
                for info in zf.infolist():
                    if not info.is_dir():
                        if not self.scan_bytes(zf.read(info.filename), f"{base}:{info.filename}"):
                            ok = False
        else:
            ok = self.scan_file(target, base)

        if ok:
            print(f"check_pii: artifact clean -> {target}")
        return ok


def git(root: Path, *args: str, check: bool = False) -> subprocess.CompletedProcess[str]:
    res = subprocess.run(
        ["git", "-C", str(root), *args],
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if check and res.returncode != 0:
        detail = res.stderr.strip() or res.stdout.strip()
        raise SystemExit(f"error: git {' '.join(args)} failed: {detail}")
    return res


def _added_lines(diff_text: str) -> str:
    return "\n".join(line for line in diff_text.splitlines() if line.startswith("+") and not line.startswith("+++"))


def _check_identity_pair(context: str, role: str, name: str, email: str) -> bool:
    if name == EXPECTED_GIT_NAME and email == EXPECTED_GIT_EMAIL:
        return True
    print(
        f"PII CHECK FAILED [{context}]: {role} is '{name} <{email}>', "
        f"expected '{EXPECTED_GIT_NAME} <{EXPECTED_GIT_EMAIL}>'",
        file=sys.stderr,
    )
    return False


def check_git_identity(root: Path) -> bool:
    name = os.environ.get("GIT_AUTHOR_NAME") or git(root, "config", "user.name").stdout.strip()
    email = os.environ.get("GIT_AUTHOR_EMAIL") or git(root, "config", "user.email").stdout.strip()
    cname = os.environ.get("GIT_COMMITTER_NAME") or name
    cemail = os.environ.get("GIT_COMMITTER_EMAIL") or email

    author_ok = _check_identity_pair("git-identity", "author", name, email)
    committer_ok = _check_identity_pair("git-identity", "committer", cname, cemail)
    return author_ok and committer_ok


def check_staged(root: Path, scanner: PiiScanner) -> bool:
    ok = True
    if not check_git_identity(root):
        ok = False
    names = git(root, "diff", "--cached", "--name-only").stdout
    if names and not scanner.scan_text(names, "staged-filenames"):
        ok = False
    diff = git(root, "diff", "--cached", "--no-color", "-U0").stdout
    added = _added_lines(diff)
    if added and not scanner.scan_text(added, "staged-diff"):
        ok = False
    if ok:
        print("check_pii: staged changes and git identity are clean.")
    return ok


def check_commit_range(root: Path, rev_args: Sequence[str], scanner: PiiScanner) -> bool:
    label = " ".join(rev_args)
    revs = git(root, "rev-list", *rev_args).stdout.strip()
    if not revs:
        return True

    ok = True
    meta = git(root, "log", "--format=%h%x09%an%x09%ae%x09%cn%x09%ce", *rev_args).stdout
    for row in meta.splitlines():
        if not row:
            continue
        parts = row.split("\t")
        if len(parts) != 5:
            continue
        sha, an, ae, cn, ce = parts
        if not _check_identity_pair(f"commit {sha}", "author", an, ae):
            ok = False
        if not _check_identity_pair(f"commit {sha}", "committer", cn, ce):
            ok = False

    msgs = git(root, "log", "--format=%H %s%n%b", *rev_args).stdout
    if msgs and not scanner.scan_text(msgs, f"commit-messages:{label}"):
        ok = False

    diffs = git(root, "log", "-p", "--no-color", "-U0", *rev_args).stdout
    added = _added_lines(diffs)
    if added and not scanner.scan_text(added, f"commit-diffs:{label}"):
        ok = False

    return ok


def check_pre_push(root: Path, scanner: PiiScanner) -> bool:
    zero = "0" * 40
    ok = True
    checked = False
    for line in sys.stdin:
        parts = line.split()
        if len(parts) < 4:
            continue
        _, local_sha, _, remote_sha = parts[:4]
        if local_sha == zero:
            continue
        checked = True
        if remote_sha == zero:
            if not check_commit_range(root, [local_sha, "--not", "--remotes"], scanner):
                ok = False
        else:
            if not check_commit_range(root, [f"{remote_sha}..{local_sha}"], scanner):
                ok = False
    if not checked:
        if not check_commit_range(root, ["origin/master..HEAD"], scanner):
            ok = False
    if ok:
        print("check_pii: all pushed commits are clean.")
    return ok


def install_hooks(root: Path) -> None:
    hooks_dir = Path(git(root, "rev-parse", "--git-path", "hooks").stdout.strip())
    if not hooks_dir.is_absolute():
        hooks_dir = root / hooks_dir
    hooks_dir.mkdir(parents=True, exist_ok=True)

    for hook_name, flag in (("pre-commit", "--staged"), ("pre-push", "--pre-push")):
        hook_path = hooks_dir / hook_name
        hook_path.write_bytes(
            (
                f'#!/usr/bin/env bash\nset -euo pipefail\nREPO_ROOT="$(git rev-parse --show-toplevel)"\n'
                f'exec python3 "$REPO_ROOT/tools/check_pii.py" {flag}\n'
            ).encode("utf-8")
        )
        hook_path.chmod(hook_path.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)

    print(f"Installed git hooks: {hooks_dir / 'pre-commit'} and {hooks_dir / 'pre-push'}")


def main(argv: Sequence[str] | None = None) -> int:
    args = list(sys.argv[1:] if argv is None else argv)
    if not args:
        print(
            "Usage: check_pii.py [--staged | --history [range] | --pre-push | --artifact <path>... | --install-hooks]",
            file=sys.stderr,
        )
        return 2

    root = repo_root()
    scanner = PiiScanner()
    mode = args[0]

    if mode == "--staged":
        return 0 if check_staged(root, scanner) else 1
    if mode == "--history":
        rev_range = args[1] if len(args) > 1 else "origin/master..HEAD"
        if check_commit_range(root, [rev_range], scanner):
            print(f"check_pii: commit history ({rev_range}) is clean.")
            return 0
        return 1
    if mode == "--pre-push":
        return 0 if check_pre_push(root, scanner) else 1
    if mode == "--artifact":
        targets = args[1:]
        if not targets:
            print("error: --artifact requires at least one path", file=sys.stderr)
            return 2
        ok = True
        for item in targets:
            if not scanner.scan_artifact(Path(item)):
                ok = False
        return 0 if ok else 1
    if mode == "--install-hooks":
        install_hooks(root)
        return 0

    print(f"error: unknown mode: {mode}", file=sys.stderr)
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
