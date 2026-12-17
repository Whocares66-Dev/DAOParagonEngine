"""check_ports.py: every function of the exe is ported once.

    python tools/check_ports.py                 # reject duplicate ports and missing or duplicate delegated pieces
    python tools/check_ports.py --list          # every exe function with more than one port, and where

A port is a Rust function, outside test code, whose doc comment opens by naming one function of the exe and its GOG
address, or which is named after an exe method (`fn set_location`) and cites that method anywhere in its doc: `/// `CCObject::Play` (0x0069B3D0) ...`. That opening is the claim "this is the exe's function", and
one exe function has exactly one such claim. When a single implementation covers two methods, join their
opening claims with "and". Other callers use that port and leave the opening claim to its implementation.
A function that implements a part of an exe function the port itself delegates (a Bevy system holding one half, a helper the port calls) opens with "Part of" instead:
`/// Part of `CCObject::Play` (0x0069B3D0): the clip handed to the body.` and the port's doc says which
parts it delegates. Parts are not counted; a second opening claim is.

Test code is not judged: files under `tests/`, `tests.rs`, `*_tests.rs`, `test_support`, `contract_tests`,
`fixtures`, and functions marked `#[test]`.
"""
import os
import re
import sys
from collections import defaultdict

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SOURCE_DIRS = ("crates", "mods")

DOC = re.compile(r"^\s*///\s?(.*)$")
ATTR = re.compile(r"^\s*#\[")
FN = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?(?:async\s+)?(?:unsafe\s+)?(?:extern\s+\"[^\"]*\"\s+)?fn\s+(\w+)")
# The opening claim: the exe function's name in backticks, then its address in parentheses.
CLAIM = re.compile(r"`([^`]+)`\s*\((0x[0-9A-Fa-f]{6,8})\b")
NEXT_CLAIM = re.compile(r"\) and " + CLAIM.pattern)
# Any citation of an exe function in a doc: its name in backticks, then its address (in parentheses or not).
PART = re.compile(r"^Part of `([^`]+)`\s*\((0x[0-9A-Fa-f]{6,8})\b")
CITE = re.compile(r"`([A-Za-z_][\w:~<>]*)`\s*\(?\s*(0x[0-9A-Fa-f]{6,8})\b")


def snake(exe_name):
    """`CCCreature::SetLocation` -> `set_location`: the Rust name a port of the method would take."""
    method = exe_name.split("::")[-1]
    return re.sub(r"(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])", "_", method).lower()


TEST_PATH = re.compile(r"(^|/)tests?(/|\.rs$)|_tests?\.rs$|test_support|contract_tests|fixtures")


def is_test_path(rel):
    return bool(TEST_PATH.search(rel.replace("\\", "/")))


def documented_functions(text, rel):
    """Yield the docs, name and location of each documented non-test function."""
    doc, attrs = [], []
    for i, line in enumerate(text.split("\n"), 1):
        d = DOC.match(line)
        if d:
            doc.append(d.group(1))
            continue
        if ATTR.match(line):
            attrs.append(line.strip())
            continue
        f = FN.match(line)
        if f and doc and not any(a.startswith("#[test") for a in attrs):
            yield doc, f.group(1), f"{rel}:{i}"
        doc, attrs = [], []


def declarations(text, rel):
    for doc, rust, where in documented_functions(text, rel):
        first = doc[0].strip()
        part = PART.match(first)
        if part:
            yield int(part.group(2), 16), None, rust, where
            continue
        claim = CLAIM.match(first)
        if claim:
            while claim:
                yield int(claim.group(2), 16), claim.group(1), rust, where
                claim = NEXT_CLAIM.match(first, claim.end())
        elif not first.startswith("Part of"):
            # A port can also name itself after the cited exe method.
            for exe, addr in CITE.findall(" ".join(doc)):
                if snake(exe) == rust:
                    yield int(addr, 16), exe, rust, where
                    break


def claims_in(text, rel):
    return [item for item in declarations(text, rel) if item[1] is not None]


def parts_in(text, rel):
    return [(addr, rust, where) for addr, exe, rust, where in declarations(text, rel) if exe is None]


def part_faults(ports, parts):
    """Key -> count of "Part of" misuse: a piece whose exe function has no port (`0xADDR:noport`), and two pieces of
    one exe function with the same Rust name, which are one piece written twice (`0xADDR:name`)."""
    faults = {}
    for addr, pieces in parts.items():
        if addr not in ports:
            faults[f"0x{addr:08X}:noport"] = len(pieces)
        names = defaultdict(int)
        for rust, _ in pieces:
            names[rust] += 1
        for rust, n in names.items():
            if n > 1:
                faults[f"0x{addr:08X}:{rust}"] = n
    return faults


def inventory(root=ROOT):
    """Collect both ports and delegated pieces in one pass over production code."""
    ports, parts = defaultdict(list), defaultdict(list)
    for top in SOURCE_DIRS:
        base = os.path.join(root, top)
        for dirpath, dirnames, files in os.walk(base):
            dirnames[:] = [d for d in dirnames if d != "target"]
            for name in files:
                if not name.endswith(".rs"):
                    continue
                path = os.path.join(dirpath, name)
                rel = os.path.relpath(path, root).replace("\\", "/")
                if is_test_path(rel):
                    continue
                with open(path, encoding="utf-8", errors="replace") as fh:
                    for addr, exe, rust, where in declarations(fh.read(), rel):
                        if exe is None:
                            parts[addr].append((rust, where))
                        else:
                            ports[addr].append((exe, rust, where))
    return ports, parts


def scan(root=ROOT):
    return inventory(root)[0]


def scan_parts(root=ROOT):
    return inventory(root)[1]


def main(argv):
    ports, parts = inventory()
    duplicates = [(a, entries) for a, entries in ports.items() if len(entries) > 1]
    for addr, entries in sorted(duplicates, key=lambda item: (-len(item[1]), item[0])):
        print(f"0x{addr:08X} {entries[0][0]} ({len(entries)})")
        for _, rust, where in sorted(entries):
            print(f"    {rust}  {where}")
    faults = part_faults(ports, parts)
    for key, count in sorted(faults.items()):
        print(f"PART MISUSE {key}: {count}")
        for rust, where in sorted(parts[int(key.split(":")[0], 16)]):
            print(f"    {rust}  {where}")
    if "--list" not in argv:
        print(f"check_ports: {len(ports)} ports, {len(duplicates)} duplicated, {len(faults)} delegation errors")
    return int(bool(duplicates or faults))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
