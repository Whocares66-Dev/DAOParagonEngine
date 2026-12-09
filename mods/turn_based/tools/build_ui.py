"""Rebuild mods/turn_based/ui/{turnorder,turnbased_tactics}.swf from their ActionScript 2 sources.

Uses JPEXS FFDec CLI (`FFDEC` environment variable or `--ffdec <dir>` containing `ffdec-cli.jar`) and Java.
The compiled `.swf` binaries are committed alongside the `.as` sources so normal Cargo builds need no JDK.

    python3 mods/turn_based/tools/build_ui.py --ffdec /path/to/ffdec
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path

MOD_ROOT = Path(__file__).resolve().parent.parent
UI_DIR = MOD_ROOT / "ui"

SWF_VERSION = 8
FPS = 30
FONT_LIBRARY = "gfxfontlib.swf"
FONTS = ["$TitleFont", "$BodyFont"]


@dataclass(frozen=True)
class Movie:
    name: str
    source: Path
    stage: tuple[int, int]

    @property
    def out(self) -> Path:
        return UI_DIR / f"{self.name}.swf"

    @property
    def script(self) -> Path:
        return self.source / "frame_1" / "DoAction.as"


MOVIES = (
    Movie("turnorder", UI_DIR / "turnorder", (1280, 720)),
    Movie("turnbased_tactics", UI_DIR / "tactics", (1024, 768)),
)


class Bits:
    def __init__(self) -> None:
        self.bits: list[int] = []

    def put(self, value: int, count: int) -> None:
        for i in range(count - 1, -1, -1):
            self.bits.append((value >> i) & 1)

    def bytes(self) -> bytes:
        padded = self.bits + [0] * (-len(self.bits) % 8)
        return bytes(int("".join(map(str, padded[i : i + 8])), 2) for i in range(0, len(padded), 8))


def rect(width_px: int, height_px: int) -> bytes:
    xmax, ymax = width_px * 20, height_px * 20
    nbits = max(xmax.bit_length(), ymax.bit_length()) + 1
    b = Bits()
    b.put(nbits, 5)
    for v in (0, xmax, 0, ymax):
        b.put(v, nbits)
    return b.bytes()


def tag(code: int, body: bytes) -> bytes:
    if len(body) < 0x3F:
        return struct.pack("<H", (code << 6) | len(body)) + body
    return struct.pack("<HI", (code << 6) | 0x3F, len(body)) + body


def shell(stage: tuple[int, int]) -> bytes:
    tags = bytearray()
    tags += tag(69, struct.pack("<I", 0))
    for index, font in enumerate(FONTS):
        body = FONT_LIBRARY.encode() + b"\0" + bytes([1, 0]) + struct.pack("<HH", 1, 1 + index)
        tags += tag(71, body + font.encode() + b"\0")
    tags += tag(12, b"\0")
    tags += tag(1, b"")
    tags += tag(0, b"")
    rest = rect(*stage) + struct.pack("<HH", FPS << 8, 1) + bytes(tags)
    return b"FWS" + bytes([SWF_VERSION]) + struct.pack("<I", 8 + len(rest)) + rest


def missing(source: str, compiled: str) -> list[str]:
    wanted = re.findall(r"^function (\w+)", source, re.MULTILINE)
    wanted += re.findall(r'"((?:TB|TurnBased)_\w+)"', source)
    return sorted({name for name in wanted if name not in compiled})


def build(ffdec_dir: Path, movie: Movie) -> int:
    jar = ffdec_dir / "ffdec-cli.jar"
    if not jar.exists():
        jar = ffdec_dir / "ffdec.jar"
    with tempfile.TemporaryDirectory() as work:
        work_dir = Path(work)
        base = work_dir / "shell.swf"
        base.write_bytes(shell(movie.stage))
        scripts = work_dir / "scripts"
        shutil.copytree(movie.source, scripts)
        made = work_dir / movie.out.name
        result = subprocess.run(
            ["java", "-jar", str(jar), "-importScript", str(base), str(made), str(scripts)],
            capture_output=True,
            text=True,
            check=False,
        )
        if result.returncode != 0 or not made.exists():
            print(result.stdout, result.stderr)
            return 1
        back = work_dir / "back"
        subprocess.run(
            ["java", "-jar", str(jar), "-export", "script", str(back), str(made)],
            capture_output=True,
            text=True,
            check=False,
        )
        exported = list(back.rglob("DoAction.as"))
        text = exported[0].read_text(encoding="utf-8", errors="replace") if exported else ""
        lost = missing(movie.script.read_text(encoding="utf-8"), text)
        if not text or lost:
            print(f"missing compiled symbols in {movie.name}: {', '.join(lost)}")
            return 1
        shutil.copyfile(made, movie.out)
    print(f"built {movie.out} ({movie.out.stat().st_size} bytes)")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--ffdec", type=Path, default=Path(os.environ.get("FFDEC", ".")))
    args = parser.parse_args()
    failed = 0
    for movie in MOVIES:
        failed |= build(args.ffdec, movie)
    return failed


if __name__ == "__main__":
    sys.exit(main())
