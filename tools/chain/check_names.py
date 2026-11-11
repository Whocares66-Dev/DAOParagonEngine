"""Gate check: a port is named after its exe function (the user's rule of 2026-11-10).

For each fn definition line a commit adds or rewrites in crates/**/*.rs (test code excluded), the fn's `///` doc is read.
If its first words are the name of an exe function (`Class::Method`, `Method`, or either in backticks or bold) and the doc
cites an address the address library names as that same function, the fn is that function's port, and its Rust name must be:
  - the Method in snake case (`ForScript_` dropped; `get_`, `is_`, `set_` kept as the exe has them; digits are words);
  - that plus one unit suffix: _ms, _secs, _degrees, _radians, _squared;
  - for a fn inside `impl Class`, either of those without a repeated class prefix.
A doc beginning "Part of `X`" or "A step of `X`" is a piece, and any doc that begins otherwise is not a port: neither is checked.

Usage: check_names.py <git dir> <base> <head> [--list out.txt]. base and head are revs or trees. Exit 1 on a miss; the --list
file gets `NAME <file>:<line> <rust name> should be <snake> (<Exe::Name> <addr>)` per miss. $ADDRLIB_CSV places the address
library."""
import bisect
import csv
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check_readings as cr  # noqa: E402

SUFFIXES = ("_ms", "_secs", "_degrees", "_radians", "_squared")
LEAD = re.compile(r"^[`*\s]*([A-Za-z_]\w*(?:::~?\w+)*)")
IMPL = re.compile(r"^(\s*)impl(?:<[^>]*>)?\s+(?:[\w:]+(?:<[^>]*>)?\s+for\s+)?([A-Za-z_]\w*)")


def snake(name):
    n = name.split("::")[-1]
    n = re.sub(r"^ForScript_", "", n)
    n = re.sub(r"([A-Za-z])([0-9])", r"\1_\2", n)
    n = re.sub(r"([a-z0-9])([A-Z])", r"\1_\2", n)
    n = re.sub(r"([A-Z]+)([A-Z][a-z])", r"\1_\2", n)
    return re.sub(r"_+", "_", n).lower()


def library():
    """(sorted entry addresses, address -> name) of the address library's function rows."""
    path = os.environ.get("ADDRLIB_CSV", r"C:\project\DAOAddressLibrary\data\addresses.csv")
    names = {}
    with open(path, encoding="utf-8") as f:
        for r in csv.DictReader(f):
            if r["kind"] == "function" and r.get("gog-1.05", "").startswith("0x"):
                names[int(r["gog-1.05"], 16)] = r["name"]
    return sorted(names), names


def doc_text(lines, i):
    """The fn's `///` lines above index i, in order, joined, with its attributes skipped."""
    out, j = [], i - 1
    while j >= 0 and (lines[j].lstrip().startswith("///") or lines[j].lstrip().startswith("#[")):
        if lines[j].lstrip().startswith("///"):
            out.insert(0, lines[j].lstrip()[3:].strip())
        j -= 1
    return " ".join(out)


def impl_class(lines, i):
    indent = len(lines[i]) - len(lines[i].lstrip())
    for j in range(i - 1, -1, -1):
        m = IMPL.match(lines[j])
        if m and len(m.group(1)) < indent:
            return m.group(2)
        if lines[j].strip() and len(lines[j]) - len(lines[j].lstrip()) < indent and not lines[j].lstrip().startswith(("#", "/", "}", ")")):
            if re.match(r"\s*(?:pub(?:\([^)]*\))?\s+)?(?:mod|fn|trait)\b", lines[j]):
                return None
    return None


def exe_function(doc, starts, names):
    """(exe name, address) when the doc's first words name the exe function behind an address it cites, else None."""
    if re.match(r"[`*\s]*(Part of|A step of)\b", doc):
        return None
    m = LEAD.match(doc)
    if not m:
        return None
    lead = m.group(1)
    for a in cr.ADDR.finditer(doc):
        n = int("0x00" + a.group(1), 16)
        i = bisect.bisect_right(starts, n) - 1
        if i < 0:
            continue
        exe = names[starts[i]]
        if exe == lead or exe.endswith("::" + lead):
            return exe, starts[i]
    return None


def check(repo, base, head):
    starts, names = library()
    misses, cache = [], {}
    for path, n, text in cr.added_lines(repo, base, head, ["crates"]):
        if not path.endswith(".rs") or cr.is_test_path(path):
            continue
        m = cr.FN.match(text)
        if not m:
            continue
        if path not in cache:
            lines = cr.read_file(repo, head, path)
            cache[path] = (lines, cr.test_lines(lines))
        lines, tests = cache[path]
        if n - 1 >= len(lines) or (n - 1) in tests:
            continue
        found = exe_function(doc_text(lines, n - 1), starts, names)
        if not found:
            continue
        exe, addr = found
        want = snake(exe)
        ok = {want}
        cls = impl_class(lines, n - 1)
        if cls and want.startswith(snake(cls) + "_"):
            ok.add(want[len(snake(cls)) + 1:])
        ok |= {w + s for w in set(ok) for s in SUFFIXES}
        rust = m.group(2)
        if rust not in ok:
            misses.append("NAME %s:%d %s should be %s (%s 0x%08X)" % (path, n, rust, want, exe, addr))
    return misses


def main():
    repo, base, head = sys.argv[1], sys.argv[2], sys.argv[3]
    out = sys.argv[sys.argv.index("--list") + 1] if "--list" in sys.argv else None
    misses = check(repo, base, head)
    print("names check: %d ports not named after their exe function" % len(misses))
    if out:
        with open(out, "w", encoding="utf-8") as f:
            f.write("\n".join(misses) + ("\n" if misses else ""))
    for s in misses[:40]:
        print(" ", s)
    sys.exit(1 if misses else 0)


if __name__ == "__main__":
    main()
