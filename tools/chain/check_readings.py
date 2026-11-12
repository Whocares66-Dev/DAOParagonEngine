"""Gate check, two rules, both about what a commit's Rust and native code is allowed to rest on (the user's rule of
2026-10-31, and of 2026-11-07: no port from an unsettled reading).

1. Every exe address new to Paragon's code (on a line the commit adds or rewrites in crates/ or native/) must have a
   stored exe reading of two blind readings reconciled from the chain driver, or a single reading the driver itself chose
   (a small straight-line function, readings == 1 with no double_read).
2. Every added line in crates/**/*.rs that calls a ported fn (a Rust fn whose doc comment cites an exe address) needs an
   exe call site: an instruction address cited on that line, or in the doc comment of the fn enclosing it, whose function
   has a reconciled reading. A port of a function is not enough: the path that reaches it has to be read too. Test code
   (crates/*/tests/, `#[cfg(test)]` and `#[test]` items, tests.rs) and a fn's calls to its own exe function's port are
   exempt. Which lines call a ported fn is rust-analyzer's answer (references of the fn's definition, so a name that
   several fns share, a method, a re-export and a macro's argument all resolve); the text only picks which ported fns to
   ask about. rust-analyzer indexes <git dir>'s files, which must be head's; when it cannot start, index or answer the
   check exits 2 with the reason, and never falls back to matching names.

Usage: check_readings.py <git dir> <base> <head> [--list out.txt]. base and head are revs or trees (`git write-tree`).
Exit 1 lists the misses, exit 2 a rust-analyzer failure; the --list file gets one per line: an address, or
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
import rules  # noqa: E402
from ra_client import RustAnalyzer  # noqa: E402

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


def named_functions(keep):
    """address -> name of the address library's functions whose name `keep` accepts."""
    path = os.environ.get("ADDRLIB_CSV", r"C:\project\DAOAddressLibrary\data\addresses.csv")
    with open(path, encoding="utf-8") as f:
        return {int(r["gog-1.05"], 16): r.get("name") or "" for r in csv.DictReader(f)
                if r["kind"] == "function" and r.get("gog-1.05") and keep(r.get("name") or "")}


def stubs():
    """The entry points the address library names `Stub::` (a constant and RET: `ReturnFalse`, `ReturnZeroFloat`, ...).
    chain.py stops these names as library plumbing and never reads them; their whole body is the stored facts' few
    instructions, so they count as read."""
    return set(named_functions(lambda n: n.startswith("Stub::")))


def daolib_mentions(repo, head, addr):
    """Whether DAOLib's dev/ notes or core source at the commit native/daolib.rev pins name the address: the reading
    that stands in for a DAOLib-owned reader (chain.py stops those unread, `daolib-prefix`). DAOLIB_REPO is the clone."""
    pin = git(repo, "show", "%s:native/daolib.rev" % head).strip()
    daolib = os.environ.get("DAOLIB_REPO", r"C:\project\DAOLib")
    pattern = r"0x0*%x\b" % addr
    r = subprocess.run(["git", "-C", daolib, "grep", "-q", "-i", "-E", pattern, pin, "--", "dev", "src"],
                       capture_output=True, text=True)
    return r.returncode == 0


_STUBS = None


def ok_at(addr):
    global _STUBS
    if _STUBS is None:
        _STUBS = stubs()
    n = int(addr, 16)
    return n in DATA_TABLES or n in _STUBS or extras.reconciled(extras.reading_at(cache_dir(), addr))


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
    """Each fn in head's crates/ whose doc comment cites an address, as (name, file, 0-based line of its `fn`, the exe
    functions the doc cites), and the file lines read."""
    files = {f.split(":", 1)[-1] for f in git(repo, "grep", "-l", "-E", r"///.*0x00[4-9A-Fa-f][0-9A-Fa-f]{5}", head, "--", "crates").splitlines()
             if f.endswith(".rs")}
    ported = []
    for path, lines in sorted(read_files(repo, head, files).items()):
        for i, line in enumerate(lines):
            m = FN.match(line)
            if m:
                funcs = containing(addrs_in("\n".join(doc_above(lines, i))), starts)
                if funcs:
                    ported.append((m.group(2), path, i, funcs))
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


class RaFailure(Exception):
    pass


def is_call(text, utf16_char, name):
    """Whether the reference to `name` at that UTF-16 column of the line is called: followed by `(` or a turbofish.
    A fn passed as a value (a system registered with Bevy, `.after(sync_area)`) calls nothing."""
    col = len(text.encode("utf-16-le")[:utf16_char * 2].decode("utf-16-le"))
    return re.match(r"\s*(\(|::\s*<)", text[col + len(name):]) is not None


def call_sites(repo, ported, added):
    """(file, 0-based line, ported fn index) for each reference rust-analyzer resolves to a ported fn on a line `added`
    lists (a set of (file, 0-based line)). One rust-analyzer session, started only when some ported fn's name is on an
    added line. A reference on a `use` line imports the name and calls nothing."""
    words = set()
    for (path, n), text in added.items():
        words |= set(re.findall(r"\w+", text))
    wanted = [k for k, p in enumerate(ported) if p[0] in words]
    if not wanted:
        return []
    out = []
    try:
        with RustAnalyzer(repo) as ra:
            for k in wanted:
                name, path, i, _ = ported[k]
                pos = ra.fn_position(path, name, near_line=i)
                if pos is None:
                    raise RaFailure("no `fn %s` at %s:%d" % (name, path, i + 1))
                refs = ra.references(path, pos[0], pos[1], declaration=True)
                if (path, pos[0], pos[1]) not in refs:
                    raise RaFailure("rust-analyzer does not know `fn %s` at %s:%d (is %s a Cargo workspace?)" % (name, path, i + 1, repo))
                for rpath, rline, rchar in refs:
                    if (rpath, rline) in added and (rpath, rline, rchar) != (path, pos[0], pos[1]) \
                            and is_call(added[(rpath, rline)], rchar, name):
                        out.append((rpath, rline, k))
    except RaFailure:
        raise
    except Exception as e:  # a timeout, a crash, an LSP error, a missing toolchain
        raise RaFailure("%s: %s" % (type(e).__name__, e))
    return sorted(set(out))


def call_site_misses(repo, base, head, starts):
    ported = ported_fns(repo, head, starts)
    if not ported:
        return []
    added = {}
    for path, n, text in added_lines(repo, base, head, ["crates"]):
        code = re.sub(r"//.*", "", text)
        # An attribute (#[derive(Clone)], #[cfg(test)]) names a macro or a cfg, never a call.
        if path.endswith(".rs") and not is_test_path(path) and not text.lstrip().startswith(("//", "#[", "#![")) and code.strip():
            added[(path, n - 1)] = code
    cache, misses = {}, []
    for path, idx, k in call_sites(repo, ported, added):
        text = added[(path, idx)]
        if re.match(r"\s*(pub(\([^)]*\))?\s+)?use\b", text):
            continue
        if path not in cache:
            lines = read_file(repo, head, path)
            cache[path] = (lines, test_lines(lines))
        lines, tests = cache[path]
        if idx >= len(lines) or idx in tests:
            continue
        name, _, _, own = ported[k]
        outer, doc = enclosing(lines, idx)
        if name == outer:
            continue
        if own & containing(addrs_in("\n".join(doc)), starts):
            continue  # a fn of the same exe function's port
        n = idx + 1
        cs = addrs_in(lines[idx]) | addrs_in("\n".join(doc))
        # An address cited on the call line itself is its call site even inside the port's own exe function: where
        # the exe inlines a function into its caller, the inlined body is all the call there is (GetPlotSummary in
        # its command handler 0x006640B0). Addresses from the doc above still exclude the port's own function.
        sites = (containing(cs, starts) - own) | containing(addrs_in(lines[idx]), starts)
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
    # A file-format reader DAOLib does counts as read where DAOLib names it; else the ownership rule's way: ask lib-agent.
    owned = named_functions(rules.daolib_owned)
    no_daolib = [a for a in missing if int(a, 16) in owned and not daolib_mentions(repo, head, int(a, 16))]
    missing = [a for a in missing if int(a, 16) not in owned or a in no_daolib]
    try:
        sites = call_site_misses(repo, base, head, starts)
    except RaFailure as e:
        print("readings check: rust-analyzer failed, the call sites are unchecked: %s" % e)
        sys.exit(2)
    print("readings check: %d exe functions the commit cites, %d without the driver's reconciled reading; %d call sites without one"
          % (len(new), len(missing), len(sites)))
    if out:
        with open(out, "w", encoding="utf-8") as f:
            f.write("\n".join(missing + sites) + ("\n" if missing or sites else ""))
    unread = [a for a in missing if a not in no_daolib]
    for line in extras.read_exits(unread[:40], os.environ.get("PORT_TAG")):
        print(line)
    for a in missing[:40]:
        if a in no_daolib:
            print("  NO DAOLIB READING %s %s: DAOLib's dev/ and core source at the pinned commit don't name it; ask lib-agent "
                  "for its reading with a dev/ note" % (a, owned[int(a, 16)]))
        else:
            print("  NO RECONCILED READING", a)
    for s in sites[:40]:
        print(" ", s)
    sys.exit(1 if missing or sites else 0)


if __name__ == "__main__":
    main()
