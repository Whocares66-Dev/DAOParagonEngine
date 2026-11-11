"""Gate check, two rules, both about what a commit's Rust and native code is allowed to rest on (the user's rule of
2026-10-31, and of 2026-11-07: no port from an unsettled reading).

1. Every exe address new to Paragon's code (on a line the commit adds or rewrites in crates/ or native/) must have a
   stored exe reading of two blind readings reconciled from the chain driver, or a single reading the driver itself chose
   (a small straight-line function, readings == 1 with no double_read).
2. Every added line in crates/**/*.rs that calls a ported fn (a Rust fn whose doc comment cites an exe address) needs an
   exe call site: an instruction address cited on that line, or in the doc comment of the fn enclosing it, whose function
   has a reconciled reading. A port of a function is not enough: the path that reaches it has to be read too. Test code
   (crates/*/tests/, `#[cfg(test)]` and `#[test]` items, tests.rs) and a fn's calls to its own exe function's port are
   exempt. A name that more than one fn in crates/ defines is ambiguous and is not followed.

Usage: check_readings.py <git dir> <base> <head> [--list out.txt]. base and head are revs or trees (`git write-tree`).
Exit 1 lists the misses; the --list file gets one per line: an address, or
`CALLSITE <file>:<line> <called fn> (<exe addr>): <why>`. $CHAIN_CACHE places the readings, $ADDRLIB_CSV the address library."""
import bisect
import csv
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import extras  # noqa: E402

ADDR = re.compile(r"0x00([4-9A-Fa-f][0-9A-Fa-f]{5})\b")
FN = re.compile(r"^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:(?:const|async|unsafe|extern\s+\"[^\"]*\")\s+)*fn\s+(\w+)")
CODE_END = 0x00AD0000  # .text ends before .rdata in the GOG exe


def cache_dir():
    return os.environ.get("CHAIN_CACHE") or os.path.join(
        os.environ.get("LOCALAPPDATA") or os.path.join(os.path.expanduser("~"), ".cache"), "paragon-chain")


def git(repo, *args):
    return subprocess.run(["git", "-C", repo, *args], capture_output=True, text=True, encoding="utf-8", errors="replace").stdout


def addrs_in(text):
    return {"0x00" + m.group(1).upper() for m in ADDR.finditer(text)}


def added_lines(repo, base, head, paths):
    """(file, new line number, text) of each line the range adds or rewrites under `paths`."""
    out, name, n = [], None, 0
    for line in git(repo, "diff", "-U0", base, head, "--", *paths).splitlines():
        if line.startswith("+++ "):
            name = line[6:] if line.startswith("+++ b/") else None
        elif line.startswith("@@"):
            m = re.search(r"\+(\d+)", line)
            n = int(m.group(1)) if m else 0
        elif line.startswith("+") and name:
            out.append((name, n, line[1:]))
            n += 1
    return out


def function_starts():
    """The exe's function entry points, sorted (the address library's function rows)."""
    path = os.environ.get("ADDRLIB_CSV", r"C:\project\DAOAddressLibrary\data\addresses.csv")
    starts = set()
    with open(path, encoding="utf-8") as f:
        for r in csv.DictReader(f):
            if r["kind"] == "function" and r.get("gog-1.05"):
                starts.add(int(r["gog-1.05"], 16))
    return sorted(starts)


def containing(addrs, starts):
    """Each cited address mapped to the function holding it: the last entry point at or before it (a cited instruction is
    covered by its function's reading). Data addresses past the code map to no function and are not held."""
    out = set()
    for a in addrs:
        n = int(a, 16)
        if n >= CODE_END:
            continue
        i = bisect.bisect_right(starts, n) - 1
        if i >= 0:
            out.add("0x%08X" % starts[i])
    return out


# Functions that are data, not behaviour: citable for the numbers they hold without the two readings, which would read
# nothing. lint.py still checks each cited number against their immediates, so a number cited to them is verified.
DATA_TABLES = {
    # CVirtualMachineCommands::InitializeCommands: 4157 instructions of PUSH name, PUSH handler, PUSH id, CALL 0x0064DD40
    # (one branch). The script commands' ids are its immediates (PrintToLogWindow's 0x52 at 0x00675357).
    0x00675210,
}


def ok_at(addr):
    return int(addr, 16) in DATA_TABLES or extras.reconciled(extras.reading_at(cache_dir(), addr))


def doc_above(lines, i):
    """The `///` and attribute lines directly above line index i."""
    out, j = [], i - 1
    while j >= 0 and (lines[j].lstrip().startswith("///") or lines[j].lstrip().startswith("#[")):
        out.append(lines[j])
        j -= 1
    return out


def read_files(repo, rev, paths):
    """path -> its lines at rev, all through one `git cat-file --batch` (a process per file is too slow over crates/)."""
    paths = list(paths)
    r = subprocess.run(["git", "-C", repo, "cat-file", "--batch"], input="".join("%s:%s\n" % (rev, x) for x in paths).encode("utf-8"),
                       capture_output=True)
    data, pos, out = r.stdout, 0, {}
    for x in paths:
        end = data.index(b"\n", pos)
        head = data[pos:end].split()
        if len(head) == 3 and head[1] == b"blob":
            size = int(head[2])
            out[x] = data[end + 1:end + 1 + size].decode("utf-8", errors="replace").splitlines()
            pos = end + 1 + size + 1
        else:
            out[x] = []
            pos = end + 1
    return out


def read_file(repo, rev, path):
    return read_files(repo, rev, [path])[path]


def test_lines(lines):
    """Indices of the lines inside an item marked `#[test]` or `#[cfg(test)]` (a mod, fn or impl): from the attribute to
    the brace that closes the item. Strings and `//` comments are dropped before braces are counted."""
    out, i = set(), 0
    while i < len(lines):
        if re.match(r"\s*#\[(test|cfg\(test\))\]", lines[i]):
            j = i
            while j < len(lines) and lines[j].lstrip().startswith("#["):
                j += 1
            depth, seen = 0, False
            k = j
            while k < len(lines):
                text = re.sub(r'"(?:\\.|[^"\\])*"', '""', re.sub(r"//.*", "", lines[k]))
                depth += text.count("{") - text.count("}")
                seen = seen or "{" in text
                if (seen and depth <= 0) or (not seen and text.rstrip().endswith(";")):
                    break
                k += 1
            out.update(range(i, min(k, len(lines) - 1) + 1))
            i = k + 1
        else:
            i += 1
    return out


def ported_fns(repo, head, starts):
    """fn name -> the exe functions its doc comment cites, for each uniquely named fn in head's crates/ whose doc cites an
    address; and the file lines read, for the call sites' enclosing fns."""
    names = {}
    for line in git(repo, "grep", "-h", "-o", "-E", r"fn\s+\w+", head, "--", "crates").splitlines():
        m = re.match(r"fn\s+(\w+)", line.split(":", 1)[-1])
        if m:
            names[m.group(1)] = names.get(m.group(1), 0) + 1
    files = {f.split(":", 1)[-1] for f in git(repo, "grep", "-l", "-E", r"///.*0x00[4-9A-Fa-f][0-9A-Fa-f]{5}", head, "--", "crates").splitlines()
             if f.endswith(".rs")}
    ported = {}
    for path, lines in sorted(read_files(repo, head, files).items()):
        for i, line in enumerate(lines):
            m = FN.match(line)
            if m and names.get(m.group(2)) == 1:
                funcs = containing(addrs_in("\n".join(doc_above(lines, i))), starts)
                if funcs:
                    ported[m.group(2)] = funcs
    return ported


def is_test_path(path):
    return bool(re.search(r"(^|/)crates/[^/]+/tests/", path)) or os.path.basename(path) == "tests.rs"


def enclosing(lines, idx):
    """(name, doc lines) of the fn enclosing line idx: the nearest `fn` above it indented less than the line."""
    indent = len(lines[idx]) - len(lines[idx].lstrip())
    for j in range(idx - 1, -1, -1):
        m = FN.match(lines[j])
        if m and len(m.group(1)) < indent:
            return m.group(2), doc_above(lines, j)
    return None, []


def call_site_misses(repo, base, head, starts):
    ported = ported_fns(repo, head, starts)
    if not ported:
        return []
    call = re.compile(r"(?<![A-Za-z0-9_])(%s)\s*\(" % "|".join(map(re.escape, sorted(ported))))
    cache, misses = {}, []
    for path, n, text in added_lines(repo, base, head, ["crates"]):
        if not path.endswith(".rs"):
            continue
        code = re.sub(r"//.*", "", text)
        # An attribute (#[derive(Clone)], #[cfg(test)]) names a macro or a cfg, never a call.
        if is_test_path(path) or text.lstrip().startswith(("//", "#[", "#![")) or not call.search(code):
            continue
        if path not in cache:
            lines = read_file(repo, head, path)
            cache[path] = (lines, test_lines(lines))
        lines, tests = cache[path]
        if n - 1 >= len(lines) or (n - 1) in tests:
            continue
        outer, doc = enclosing(lines, n - 1)
        for m in call.finditer(code):
            name = m.group(1)
            if FN.match(text) and FN.match(text).group(2) == name:
                continue  # the definition itself
            if name == outer:
                continue
            own = ported[name]
            if own & containing(addrs_in("\n".join(doc)), starts):
                continue  # a fn of the same exe function's port
            cs = addrs_in(text) | addrs_in("\n".join(doc))
            # An address cited on the call line itself is its call site even inside the port's own exe function: where
            # the exe inlines a function into its caller, the inlined body is all the call there is (GetPlotSummary in
            # its command handler 0x006640B0). Addresses from the doc above still exclude the port's own function.
            sites = (containing(cs, starts) - own) | containing(addrs_in(text), starts)
            where = "%s:%d %s (%s)" % (path, n, name, ",".join(sorted(own)))
            if not sites:
                misses.append("CALLSITE %s: no exe call site cited" % where)
            elif not any(ok_at(s) for s in sites):
                misses.append("CALLSITE %s: call site %s in %s has no reconciled reading" % (
                    where, ",".join(sorted(cs)), ",".join(sorted(sites))))
    return misses


def main():
    repo, base, head = sys.argv[1], sys.argv[2], sys.argv[3]
    out = sys.argv[sys.argv.index("--list") + 1] if "--list" in sys.argv else None
    starts = function_starts()
    cited = set()
    for _, _, text in added_lines(repo, base, head, ["crates", "native"]):
        cited |= addrs_in(text)
    new = sorted(containing(cited, starts))  # every function a commit writes about, new to the code or not
    missing = [a for a in new if not ok_at(a)]
    sites = call_site_misses(repo, base, head, starts)
    print("readings check: %d exe functions the commit cites, %d without the driver's reconciled reading; %d call sites without one"
          % (len(new), len(missing), len(sites)))
    if out:
        with open(out, "w", encoding="utf-8") as f:
            f.write("\n".join(missing + sites) + ("\n" if missing or sites else ""))
    for a in missing[:40]:
        print("  NO RECONCILED READING", a)
    for s in sites[:40]:
        print(" ", s)
    sys.exit(1 if missing or sites else 0)


if __name__ == "__main__":
    main()
