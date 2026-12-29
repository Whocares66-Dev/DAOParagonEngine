#!/usr/bin/env python3
"""Pre-merge workspace check across Windows, macOS, and Linux.

Runs rustfmt (rewriting, or `--check` to fail instead), `tools/chain/lint.py`,
`tools/check_ports.py`, `cargo clippy --workspace --all-targets -- -D warnings`,
`paragon-core` broken intra-doc link check, bundled WASM mod build/fmt/clippy/test,
pipeline unit tests, `cargo test --workspace`, and `cargo build --workspace`.

Usage:
  python3 tools/check.py            Format, lint (warn), clippy, doc links, mods, tests, build
  python3 tools/check.py --check    Fail on formatting instead of rewriting
  python3 tools/check.py --lint     Treat tools/chain/lint.py flags as errors
"""

from __future__ import annotations

import argparse
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Sequence

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import build_wasm_mod  # noqa: E402
import check_pii  # noqa: E402
import package  # noqa: E402


def _banner(title: str) -> None:
    print(f"== {title}", flush=True)


def parse_args(argv: Sequence[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Run pre-merge checks across Windows, macOS, and Linux."
    )
    parser.add_argument(
        "--check",
        action="store_true",
        help="Fail on formatting differences instead of rewriting files",
    )
    parser.add_argument(
        "--lint",
        action="store_true",
        help="Fail on tools/chain/lint.py flags (otherwise printed as warnings)",
    )
    return parser.parse_args(argv)


def main(argv: Sequence[str] | None = None) -> int:
    args = parse_args(argv)
    root = check_pii.repo_root()
    os_name, _, _ = package.detect_platform()

    _banner("format")
    fmt_args = ["fmt", "--all", "--check"] if args.check else ["fmt", "--all"]
    package.run_cargo(root, os_name, fmt_args)

    _banner("lint")
    with tempfile.NamedTemporaryFile(prefix="paragon-lint-", suffix=".patch", delete=False) as tmp:
        lint_patch = Path(tmp.name)
    try:
        check_pii.git(root, "diff", f"--output={lint_patch}", "master...HEAD", "--", "crates", "native")
        lint_res = subprocess.run([sys.executable, str(SCRIPT_DIR / "chain" / "lint.py"), str(lint_patch)], cwd=str(root))
        if lint_res.returncode != 0:
            if args.lint:
                raise SystemExit("error: lint failed")
            print("lint: flags above are warnings (--lint makes them fail)", flush=True)
    finally:
        lint_patch.unlink(missing_ok=True)

    _banner("one port per exe function")
    if subprocess.run([sys.executable, str(SCRIPT_DIR / "check_ports.py")], cwd=str(root)).returncode != 0:
        raise SystemExit("error: check_ports.py failed")

    _banner("pipeline tests")
    if (
        subprocess.run([sys.executable, "-m", "unittest", str(SCRIPT_DIR / "test_pipeline.py")], cwd=str(root)).returncode
        != 0
    ):
        raise SystemExit("error: test_pipeline.py failed")

    _banner("clippy")
    package.run_cargo(root, os_name, ["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"])

    _banner("core doc links")
    package.run_cargo(
        root,
        os_name,
        ["doc", "-p", "paragon-core", "--no-deps", "--document-private-items"],
        env_overrides={"RUSTDOCFLAGS": "-D rustdoc::broken_intra_doc_links"},
    )

    _banner("bundled WASM mods")
    build_wasm_mod.check_all_mods(root, check_fmt=args.check)

    _banner("tests")
    test_args = ["test", "--workspace", "--no-fail-fast"] if os_name != "windows" else ["test", "--workspace"]
    package.run_cargo(root, os_name, test_args)

    _banner("build")
    package.run_cargo(root, os_name, ["build", "--workspace"])

    _banner("all passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
