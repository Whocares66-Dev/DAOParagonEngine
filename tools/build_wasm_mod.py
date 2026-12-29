#!/usr/bin/env python3
"""Build one or all Paragon WASM mod crates to `wasm32-wasip2` with scrubbed local paths
and copy each resulting `.wasm` next to its `modinfo.json`.

Runs identically on Windows, macOS, and Linux.

Usage:
  python3 tools/build_wasm_mod.py --all
  python3 tools/build_wasm_mod.py mods/photocam [output_name.wasm]
"""

from __future__ import annotations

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

import check_pii  # noqa: E402

PACKAGE_NAME_RE = re.compile(r'(?m)^name\s*=\s*"([^"]+)"')


def cargo_home_dir() -> Path:
    env_home = os.environ.get("CARGO_HOME")
    if env_home:
        return Path(env_home)
    return Path.home() / ".cargo"


def remap_rustflags(root: Path) -> str:
    """Return `--remap-path-prefix` flags that scrub Cargo, repo, and home paths."""
    flags = [
        f"--remap-path-prefix={cargo_home_dir()}=/cargo",
        f"--remap-path-prefix={root}=/paragon",
    ]
    home = os.environ.get("HOME") or os.environ.get("USERPROFILE") or str(Path.home())
    if home:
        flags.append(f"--remap-path-prefix={home}=/build")
    return " ".join(flags)


def cargo_env(extra: dict[str, str] | None = None) -> dict[str, str]:
    env = os.environ.copy()
    cargo_bin = str(cargo_home_dir() / "bin")
    path_val = env.get("PATH", "")
    parts = path_val.split(os.pathsep) if path_val else []
    if cargo_bin not in parts:
        env["PATH"] = f"{cargo_bin}{os.pathsep}{path_val}" if path_val else cargo_bin
    if extra:
        env.update(extra)
    return env


def ensure_wasm_target() -> None:
    env = cargo_env()
    if shutil.which("rustup", path=env.get("PATH")) is None:
        return
    res = subprocess.run(["rustup", "target", "list", "--installed"], capture_output=True, text=True, env=env)
    if res.returncode == 0 and "wasm32-wasip2" not in res.stdout.splitlines():
        raise SystemExit(
            "error: missing Rust target 'wasm32-wasip2'. Install it with: rustup target add wasm32-wasip2"
        )


def discover_mod_crates(root: Path) -> list[Path]:
    mods_root = root / "mods"
    if not mods_root.is_dir():
        return []
    found: list[Path] = []
    for entry in sorted(mods_root.iterdir()):
        if entry.is_dir() and (entry / "Cargo.toml").is_file() and (entry / "modinfo.json").is_file():
            found.append(entry)
    return found


def build_one_mod(root: Path, mod_dir: Path, explicit_out: Path | None = None) -> Path:
    manifest = mod_dir / "Cargo.toml"
    if not manifest.is_file():
        raise SystemExit(f"error: missing Cargo.toml in {mod_dir}")

    remap = remap_rustflags(root)
    prev_rustflags = os.environ.get("RUSTFLAGS", "").strip()
    rustflags = f"{prev_rustflags} {remap}".strip() if prev_rustflags else remap
    env = cargo_env({"CARGO_INCREMENTAL": "0", "RUSTFLAGS": rustflags})

    res = subprocess.run(
        ["cargo", "build", "--manifest-path", str(manifest), "--target", "wasm32-wasip2", "--release"],
        cwd=str(root),
        env=env,
    )
    if res.returncode != 0:
        raise SystemExit(f"error: cargo build failed for {manifest}")

    text = manifest.read_text(encoding="utf-8")
    m = PACKAGE_NAME_RE.search(text)
    if not m:
        raise SystemExit(f"error: cannot read package name from {manifest}")
    pkg_name = m.group(1)

    wasm_src = mod_dir / "target" / "wasm32-wasip2" / "release" / f"{pkg_name}.wasm"
    if not wasm_src.is_file():
        raise SystemExit(f"error: expected compiled component at {wasm_src}")

    wasm_out = explicit_out if explicit_out is not None else (mod_dir / f"{pkg_name}.wasm")
    wasm_out.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(wasm_src, wasm_out)
    print(f"Built {wasm_out} ({wasm_out.stat().st_size} bytes)")
    return wasm_out


def build_all_mods(root: Path) -> list[Path]:
    ensure_wasm_target()
    mod_dirs = discover_mod_crates(root)
    if not mod_dirs:
        raise SystemExit(f"error: no WASM mod crates found under {root / 'mods'}")
    return [build_one_mod(root, mod_dir) for mod_dir in mod_dirs]


def test_all_mods(root: Path) -> None:
    env = cargo_env()
    for mod_dir in discover_mod_crates(root):
        manifest = str(mod_dir / "Cargo.toml")
        if subprocess.run(["cargo", "test", "--manifest-path", manifest], cwd=str(root), env=env).returncode != 0:
            raise SystemExit(f"error: cargo test failed for {manifest}")


def check_all_mods(root: Path, *, check_fmt: bool = False) -> None:
    env = cargo_env()
    build_all_mods(root)
    for mod_dir in discover_mod_crates(root):
        manifest = str(mod_dir / "Cargo.toml")
        mod_fmt = ["cargo", "fmt", "--manifest-path", manifest] + (["--check"] if check_fmt else [])
        if subprocess.run(mod_fmt, cwd=str(root), env=env).returncode != 0:
            raise SystemExit(f"error: cargo fmt failed for {manifest}")
        if (
            subprocess.run(
                ["cargo", "clippy", "--manifest-path", manifest, "--target", "wasm32-wasip2", "--", "-D", "warnings"],
                cwd=str(root),
                env=env,
            ).returncode
            != 0
        ):
            raise SystemExit(f"error: cargo clippy failed for {manifest}")
    test_all_mods(root)


def main(argv: Sequence[str] | None = None) -> int:
    args = list(sys.argv[1:] if argv is None else argv)
    root = check_pii.repo_root()

    if not args or args[0] == "--all":
        build_all_mods(root)
        return 0
    if args[0] in ("-h", "--help"):
        print(__doc__.strip())
        return 0

    ensure_wasm_target()
    mod_dir = Path(args[0])
    if not mod_dir.is_absolute():
        mod_dir = (Path.cwd() / mod_dir).resolve()
    explicit_out = Path(args[1]) if len(args) > 1 and args[1] else None
    build_one_mod(root, mod_dir, explicit_out)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
