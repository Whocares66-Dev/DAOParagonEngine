"""check_ports.py: every function of the exe is ported once.

    python tools/check_ports.py                 # exit 1 on a duplicated port or a stale baseline
    python tools/check_ports.py --list          # every exe function with more than one port, and where
    python tools/check_ports.py --lower         # rewrite the baseline down to today's counts (never up)

A port is a Rust function, outside test code, whose doc comment opens by naming one function of the exe and its GOG
address, or which is named after an exe method (`fn set_location`) and cites that method anywhere in its doc: `/// `CCObject::Play` (0x0069B3D0) ...`. That opening is the claim "this is the exe's function", and
one exe function has exactly one such claim. Every other caller of the behaviour calls that port; it does not copy it,
and it does not open its doc with the exe function's name. A function that implements a part of an exe function the
port itself delegates (a Bevy system holding one half, a helper the port calls) opens with "Part of" instead:
`/// Part of `CCObject::Play` (0x0069B3D0): the clip handed to the body.` and the port's doc says which
parts it delegates. Parts are not counted; a second opening claim is.

Test code is not judged: files under `tests/`, `tests.rs`, `*_tests.rs`, `test_support`, `contract_tests`,
`fixtures`, and functions marked `#[test]`.

`tools/ports_baseline.txt` lists the exe functions that had more than one port when this check was written, with the
count each had. It may only go down: a count above its baseline line, or a duplicated function not in it, fails; so
does a count below its line, until `--lower` writes the lower count back. Never raise or add a line by hand.
"""
import os
import re
import sys
from collections import defaultdict

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BASELINE = os.path.join(ROOT, "tools", "ports_baseline.txt")
PARTS_BASELINE = os.path.join(ROOT, "tools", "ports_parts_baseline.txt")
SOURCE_DIRS = ("crates", "mods")

DOC = re.compile(r"^\s*///\s?(.*)$")
ATTR = re.compile(r"^\s*#\[")
FN = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?(?:async\s+)?(?:unsafe\s+)?(?:extern\s+\"[^\"]*\"\s+)?fn\s+(\w+)")
# The opening claim: the exe function's name in backticks, then its address in parentheses.
CLAIM = re.compile(r"^`([^`]+)`\s*\((0x[0-9A-Fa-f]{6,8})\b")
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


def parts_in(text, rel):
    """(address, rust fn, file:line) for each function in `text` whose doc opens with "Part of `Name` (0xADDR)"."""
    out = []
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
            m = PART.match(doc[0].strip())
            if m:
                out.append((int(m.group(2), 16), f.group(1), f"{rel}:{i}"))
        doc, attrs = [], []
    return out


def claims_in(text, rel):
    """(address, exe name, rust fn, line) for each function in `text` whose doc opens with a claim."""
    out = []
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
            c = CLAIM.match(doc[0].strip())
            if c:
                out.append((int(c.group(2), 16), c.group(1), f.group(1), f"{rel}:{i}"))
            elif not doc[0].strip().startswith("Part of"):
                # A function named after an exe method whose doc cites that method is its port too, whatever the
                # doc opens with: `fn set_location` citing `CCCreature::SetLocation` (0x006B6BC0).
                for exe, addr in CITE.findall(" ".join(doc)):
                    if snake(exe) == f.group(1):
                        out.append((int(addr, 16), exe, f.group(1), f"{rel}:{i}"))
                        break
        doc, attrs = [], []
    return out


def scan_parts(root=ROOT):
    """Address -> [(rust fn, file:line)] of the "Part of" pieces over every non-test Rust file."""
    parts = defaultdict(list)
    for top in SOURCE_DIRS:
        for dirpath, dirnames, files in os.walk(os.path.join(root, top)):
            dirnames[:] = [d for d in dirnames if d != "target"]
            for name in files:
                if not name.endswith(".rs"):
                    continue
                path = os.path.join(dirpath, name)
                rel = os.path.relpath(path, root).replace("\\", "/")
                if is_test_path(rel):
                    continue
                with open(path, encoding="utf-8", errors="replace") as fh:
                    for addr, rust, where in parts_in(fh.read(), rel):
                        parts[addr].append((rust, where))
    return parts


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


def scan(root=ROOT):
    """Address -> [(exe name, rust fn, file:line)] over every non-test Rust file."""
    ports = defaultdict(list)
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
                    for addr, exe, rust, where in claims_in(fh.read(), rel):
                        ports[addr].append((exe, rust, where))
    return ports


def read_baseline(path=BASELINE):
    base = {}
    if os.path.exists(path):
        with open(path, encoding="utf-8") as fh:
            for line in fh:
                line = line.split("#", 1)[0].strip()
                if line:
                    addr, count = line.split()[:2]
                    base[int(addr, 16)] = int(count)
    return base


def write_baseline(counts, path=BASELINE):
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write("# Exe functions with more than one port (tools/check_ports.py). Counts only go down: fold the copies\n")
        fh.write("# into the one port and run `python tools/check_ports.py --lower`. Never raise or add a line.\n")
        for addr in sorted(counts):
            fh.write(f"0x{addr:08X} {counts[addr]}\n")


def judge(ports, base):
    """(errors, stale) for the ports found against the baseline."""
    errors, stale = [], []
    for addr, found in sorted(ports.items()):
        n, allowed = len(found), base.get(addr, 1)
        if n > allowed:
            where = "; ".join(f"{rust} at {w}" for _, rust, w in found)
            errors.append(f"0x{addr:08X} {found[0][0]}: {n} ports (allowed {allowed}): {where}")
    for addr, allowed in sorted(base.items()):
        n = len(ports.get(addr, ()))
        if n < allowed:
            stale.append(f"0x{addr:08X}: {n} ports now, baseline {allowed}")
    return errors, stale


def read_parts_baseline(path=PARTS_BASELINE):
    base = {}
    if os.path.exists(path):
        with open(path, encoding="utf-8") as fh:
            for line in fh:
                line = line.split("#", 1)[0].strip()
                if line:
                    key, count = line.split()[:2]
                    base[key] = int(count)
    return base


def write_parts_baseline(faults, path=PARTS_BASELINE):
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write("# \"Part of\" pieces with no port, or one piece written twice (tools/check_ports.py). Only goes down.\n")
        for key in sorted(faults):
            fh.write(f"{key} {faults[key]}\n")


def judge_parts(faults, base):
    errors, stale = [], []
    for key, n in sorted(faults.items()):
        if n > base.get(key, 0):
            errors.append(f"{key}: {n} (allowed {base.get(key, 0)})")
    for key, allowed in sorted(base.items()):
        if faults.get(key, 0) < allowed:
            stale.append(f"{key}: {faults.get(key, 0)} now, baseline {allowed}")
    return errors, stale


def main(argv):
    ports = scan()
    base = read_baseline()
    faults = part_faults(ports, scan_parts())
    pbase = read_parts_baseline()
    if "--list" in argv:
        for addr, found in sorted(ports.items(), key=lambda kv: -len(kv[1])):
            if len(found) > 1:
                print(f"0x{addr:08X} {found[0][0]} ({len(found)})")
                for exe, rust, where in found:
                    print(f"    {rust}  {where}")
        return 0
    if "--lower" in argv:
        lowered = {a: min(c, len(ports.get(a, ()))) for a, c in base.items()}
        write_baseline({a: c for a, c in lowered.items() if c > 1})
        write_parts_baseline({k: min(c, faults.get(k, 0)) for k, c in pbase.items() if faults.get(k, 0) > 0})
        print(f"baseline lowered: {sum(base.values()) - sum(c for c in lowered.values() if c > 1)} ports fewer")
        return 0
    errors, stale = judge(ports, base)
    perrors, pstale = judge_parts(faults, pbase)
    errors += [f"PART MISUSE {e}" for e in perrors]
    stale += [f"parts {s}" for s in pstale]
    for e in errors:
        print(f"DUPLICATE PORT {e}")
    for s in stale:
        print(f"STALE BASELINE {s} (run `python tools/check_ports.py --lower`)")
    debt = sum(base.values()) - len(base)
    print(f"check_ports: {len(errors)} duplicated, {len(stale)} stale; baseline debt {debt} extra ports in {len(base)} functions")
    return 1 if errors or stale else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
