#!/usr/bin/env python3
"""Minimal macOS arm64 compatibility patches for NVIDIA PhysX 5.9.1."""
from pathlib import Path
import sys

root = Path(sys.argv[1]) if len(sys.argv) > 1 else Path.cwd()

def patch(rel: str, old: str, new: str) -> None:
    p = root / rel
    text = p.read_text(encoding="utf-8")
    if new in text:
        return
    if old not in text:
        raise RuntimeError(f"Expected snippet not found in {p}")
    p.write_text(text.replace(old, new), encoding="utf-8")

# 1. FdUnixFPU.cpp assumed PX_OSX implies x86_64 SSE (_mm_getcsr / xmmintrin.h).
#    Gate SSE branches on PX_INTEL_FAMILY so Apple Silicon uses standard <fenv.h>.
fpu = root / "physx/source/foundation/unix/FdUnixFPU.cpp"
fpu_text = fpu.read_text(encoding="utf-8")
fpu_text = fpu_text.replace("#if PX_OSX\n", "#if PX_OSX && PX_INTEL_FAMILY\n")
fpu_text = fpu_text.replace("#elif PX_OSX\n", "#elif PX_OSX && PX_INTEL_FAMILY\n")
fpu.write_text(fpu_text, encoding="utf-8")

# 2. FdTempAllocator.cpp passes size_t (unsigned long on macOS) to PxHighestSetBit,
#    which is ambiguous between uint32_t and uint64_t on LP64 Darwin.
patch(
    "physx/source/foundation/FdTempAllocator.cpp",
    "PxHighestSetBit(PxU32(size) + sizeof(Chunk) - 1)",
    "PxHighestSetBit(PxU32(size + sizeof(Chunk) - 1))",
)

# 3. SnSerialUtils.cpp only checked PX_OSX && PX_X64, omitting Apple Silicon (PX_A64).
patch(
    "physx/source/physxextensions/src/serialization/SnSerialUtils.cpp",
    "#elif PX_OSX && PX_X64",
    "#elif PX_OSX && (PX_X64 || PX_A64)",
)
