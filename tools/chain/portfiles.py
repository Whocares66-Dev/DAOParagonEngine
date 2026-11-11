"""The port files `chain.py take` writes: one `<run>/port/<addr>.md` a taken function, holding what a porter would otherwise
look up (see .claude/skills/port-pipeline/SKILL.md, step 2), and the grouping `take` hands a porter's batch out by.

Location is found at take time on origin/master: the Rust fn whose code cites the exe function's address (a doc comment
above a fn, or a line inside it). Only when nothing cites it does the reading's own `paragon` file:line stand in, and the
file says which one it was. Everything here that reads the repository goes through two callables (`citations`, `read`),
so the tests need no git."""
import os
import re
import subprocess

import check_readings as cr

CITED = "located by citation"
FROM_READING = "from the reading, may be stale"
WINDOW = 12  # disassembly lines each side of a difference's instruction
MAX_CALLERS = 40


def hexa(v):
    return "0x%08X" % v


def citation_index(repo, rev="origin/master"):
    """Exe address (int) -> [(path, 1-based line)]: every address `check_readings.ADDR` finds on a line of a non-test .rs
    file under crates/ at rev, from one `git grep`."""
    r = subprocess.run(["git", "-C", repo, "grep", "-n", "-I", "-E", "0x00[4-9A-Fa-f][0-9A-Fa-f]{5}\\b", rev, "--", "crates"],
                       capture_output=True)
    out = {}
    for line in r.stdout.decode("utf-8", "replace").splitlines():
        parts = line.split(":", 3)  # rev:path:line:text
        if len(parts) < 4 or not parts[1].endswith(".rs") or cr.is_test_path(parts[1]):
            continue
        for a in cr.addrs_in(parts[3]):
            out.setdefault(int(a, 16), []).append((parts[1], int(parts[2])))
    return out


def fn_span(lines, idx):
    """(start, end) 0-based inclusive: the fn whose `fn` line is idx, its doc and attributes above it, to its closing brace
    (a fn that ends on its signature's `;` or its own line ends there)."""
    m = cr.FN.match(lines[idx])
    indent = len(m.group(1))
    start = idx - len(cr.doc_above(lines, idx))
    end = idx
    for j in range(idx, len(lines)):
        s = lines[j]
        if j > idx and s.strip() and len(s) - len(s.lstrip()) <= indent and s.lstrip().startswith("}"):
            end = j
            break
        if j == idx and (s.rstrip().endswith(";") or (s.rstrip().endswith("}") and "{" in s)):
            end = j
            break
        end = j
    return start, end


def enclosing_fn(lines, idx):
    """The `fn` line index enclosing the cited line idx (0-based), and whether the citation is in that fn's doc.

    A citation in a doc comment or attribute belongs to the fn the doc is above; any other line, to the nearest fn above
    it indented less than the line."""
    s = lines[idx].lstrip()
    if s.startswith("///") or s.startswith("#["):
        for j in range(idx + 1, len(lines)):
            t = lines[j].lstrip()
            if t.startswith("///") or t.startswith("#[") or not t.strip():
                continue
            return (j, True) if cr.FN.match(lines[j]) else (None, False)
        return None, False
    indent = len(lines[idx]) - len(lines[idx].lstrip())
    for j in range(idx, -1, -1):
        m = cr.FN.match(lines[j])
        if m and (len(m.group(1)) < indent or j == idx):
            return j, False
    return None, False


def locate(addr, citations, read):
    """Where the exe function addr (int) is ported: a dict with `how` (CITED), path, name, start/end (1-based lines of the
    fn with its doc), lines (the file's), or None when no code cites it. A fn whose doc cites the address wins over a fn that
    only calls it; then the fn citing it most."""
    best, best_key = None, None
    per_fn = {}
    for path, line in citations.get(addr, []):
        lines = read(path)
        if not lines or line - 1 >= len(lines):
            continue
        j, in_doc = enclosing_fn(lines, line - 1)
        if j is None:
            continue
        e = per_fn.setdefault((path, j), [0, False])
        e[0] += 1
        e[1] = e[1] or in_doc
    for (path, j), (n, in_doc) in sorted(per_fn.items()):
        key = (in_doc, n)
        if best_key is None or key > best_key:
            best, best_key = (path, j), key
    if best is None:
        return None
    path, j = best
    lines = read(path)
    s, e = fn_span(lines, j)
    return {"how": CITED, "path": path, "name": cr.FN.match(lines[j]).group(2), "start": s + 1, "end": e + 1, "lines": lines}


def from_reading(answer):
    """The fallback location: the reading's first `paragon` entry (file, line), no code read; may be stale."""
    for p in (answer or {}).get("paragon") or []:
        if p.get("file", "").endswith(".rs"):
            return {"how": FROM_READING, "path": p["file"], "line": p.get("line"), "name": None, "start": None, "end": None,
                    "lines": None}
    return None


def module_of(path):
    """(crate, module) of crates/<crate>/src/<module>[.rs|/...]; module None when the file is not under src/."""
    m = re.match(r"crates/([^/]+)/src/(?:([^/]+?)(?:\.rs)?(?:/|$))?", path or "")
    return (m.group(1), m.group(2)) if m else (None, None)


def tests_home(found):
    """The file a test for this function goes in: the test file most of its existing tests (`tests_naming`'s
    `path:line: text` lines) are in; None when it has none (check_test_files: a function's tests stay in one file)."""
    paths = [t.split(":", 1)[0] for t in found]
    return max(sorted(set(paths)), key=paths.count) if paths else None


def module_tests_home(path, repo, rev="origin/master"):
    """For a function with no tests yet: the test file holding the tests of its code's file, else of its module (the
    crates/*/tests file citing most of the addresses that module's files cite); None when the module has none."""
    crate, mod = module_of(path)
    if not crate or not mod:
        return None
    src = "crates/%s/src/%s" % (crate, mod)
    for spec in ([path], [src, src + ".rs"]):  # the code's own file first, then its whole module
        home = _tests_citing(spec, crate, repo, rev)
        if home:
            return home
    return None


def _tests_citing(spec, crate, repo, rev):
    """The crates/<crate>/tests file citing most of the exe addresses the files of `spec` cite; None when none does."""
    g = subprocess.run(["git", "-C", repo, "grep", "-h", "-o", "-I", "-E", "0x00[0-9A-Fa-f]{6}", rev, "--", *spec],
                       capture_output=True)
    addrs = {a.lower() for a in g.stdout.decode("utf-8", "replace").split()}
    if not addrs:
        return None
    t = subprocess.run(["git", "-C", repo, "grep", "-o", "-I", "-E", "0x00[0-9A-Fa-f]{6}", rev, "--",
                        "crates/%s/tests" % crate], capture_output=True)
    hits = []
    for line in t.stdout.decode("utf-8", "replace").splitlines():
        parts = line.split(":")
        if len(parts) >= 3 and parts[-1].lower() in addrs:
            hits.append(parts[1])
    return max(sorted(set(hits)), key=hits.count) if hits else None


def group_key(addr, loc):
    """What a batch shares: the located file, then its module (crate, module)."""
    path = loc["path"] if loc else ""
    return (path, module_of(path))


def order_for_take(free, locs, count, held=0, ok=lambda f: True):
    """Functions (of `free`, in order) to hand out for `count` places: groups by located file, whole groups first (the
    largest, then by path); then what remains is filled from the groups' leftovers. `ok` refuses a function (its call-graph
    neighbours are another tag's); `locs` maps function -> location or None. Functions with no location form no group:
    they come last, in order."""
    groups = {}
    for f in free:
        groups.setdefault(group_key(f, locs.get(f)), []).append(f)
    keyed = sorted(((k, g) for k, g in groups.items() if k[0]), key=lambda kg: (-len(kg[1]), kg[0][1][0] or "", kg[0][0]))
    picked = []
    left = []
    for k, g in keyed:
        usable = [f for f in g if ok(f)]
        room = count - held - len(picked)
        if room <= 0:
            break
        if len(usable) <= room:
            picked += usable
        else:
            left.append(usable)
    for usable in left + [[f for f in groups.get(("", (None, None)), []) if ok(f)]]:
        for f in usable:
            if held + len(picked) >= count:
                return picked
            picked.append(f)
    return picked


def callers_of(name, path, repo, rev="origin/master"):
    """`path:line` of each text match of `name(` in crates/ except the fn's own definition: a word-boundary search, not a
    call graph."""
    r = subprocess.run(["git", "-C", repo, "grep", "-n", "-I", "-E", r"\b%s\s*\(" % re.escape(name), rev, "--", "crates"],
                       capture_output=True)
    out = []
    for line in r.stdout.decode("utf-8", "replace").splitlines():
        parts = line.split(":", 3)
        if len(parts) < 4 or not parts[1].endswith(".rs"):
            continue
        if re.search(r"\bfn\s+%s\b" % re.escape(name), parts[3]):
            continue
        out.append("%s:%s" % (parts[1], parts[2]))
    return out


def disasm_window(disassembly, ins, window=WINDOW):
    """The lines within `window` of the instruction at address ins (int) in a facts disassembly; the instruction marked."""
    lines = (disassembly or "").splitlines()
    pat = re.compile(r"^0*%x:" % ins, re.I)
    for k, s in enumerate(lines):
        if pat.match(s):
            return ["%s%s" % (">> " if j == k else "   ", lines[j]) for j in range(max(0, k - window), min(len(lines), k + window + 1))]
    return None


def tests_naming(names, addr, repo, rev="origin/master"):
    """`path:line: text` of the lines in crates' test files (crates/*/tests, tests.rs, and the lines after a file's
    #[cfg(test)]) that name the address or one of `names` as a word."""
    pats = ["0x0*%x\\b" % addr] + [r"\b%s\b" % re.escape(n) for n in names if n]
    r = subprocess.run(["git", "-C", repo, "grep", "-n", "-I", "-i", "-E", "|".join(pats), rev, "--", "crates"], capture_output=True)
    cfg = {}
    out = []
    for line in r.stdout.decode("utf-8", "replace").splitlines():
        parts = line.split(":", 3)
        if len(parts) < 4 or not parts[1].endswith(".rs"):
            continue
        path, n = parts[1], int(parts[2])
        if not cr.is_test_path(path):
            if path not in cfg:
                g = subprocess.run(["git", "-C", repo, "grep", "-n", "-F", "#[cfg(test)]", rev, "--", path], capture_output=True)
                lines = g.stdout.decode("utf-8", "replace").splitlines()
                cfg[path] = int(lines[0].split(":")[2]) if lines else None
            if cfg[path] is None or n < cfg[path]:
                continue
        out.append("%s:%d: %s" % (path, n, parts[3].strip()[:140]))
    return out


def calls_text(callee, facts_dir):
    """What `chain.py calls <callee>` prints, as lines: each direct CALL site to callee, from the facts store."""
    import json

    def facts(addr):
        p = os.path.join(facts_dir, "0x%08X.json" % int(addr, 16))
        return json.load(open(p, encoding="utf-8"))["value"] if os.path.exists(p) else None
    c = int(callee, 16)
    f = facts(callee)
    if f is None:
        return ["%s: not in the facts store" % callee]
    out = []
    for r in f.get("callers") or []:
        caller = r["address"] if isinstance(r, dict) else r
        g = facts(caller)
        sites = re.findall(r"^([0-9a-f]{8}): CALL 0x0*%x\b" % c, (g or {}).get("disassembly") or "", re.M | re.I)
        out.append("from %s %s: %s" % (caller, (g or {}).get("name", "(no facts)"), ", ".join("0x" + s.upper() for s in sites) or "no direct CALL"))
    return out


def render(addr, name, answer, loc, facts_val, repo, facts_dir, citations, read, spec_path, run_name):
    """The port file's text for the exe function addr (a hex string)."""
    a = int(addr, 16)
    o = ["# Port file: %s %s" % (addr, name or ""), "", "Run %s. Spec: %s (the reconciled reading)." % (run_name, spec_path), ""]
    loc = loc or from_reading(answer)
    o += ["## 1. Location", ""]
    if loc is None:
        o += ["Nothing cites %s in crates/ at origin/master and the reading names no Paragon file: the function is missing; "
              "find the module that does this work (the spec's Callers and Paragon sections), then cite the address there." % addr, ""]
    elif loc["how"] == CITED:
        o += ["%s: `%s` in `%s` lines %d-%d (the fn whose code cites %s)." % (CITED, loc["name"], loc["path"], loc["start"], loc["end"], addr),
              "This was found on origin/master at take time; no search is needed.", ""]
    else:
        o += ["%s: the reading's Paragon entry `%s:%s`. Nothing cites %s, so this location may be stale: check it before you edit." %
              (FROM_READING, loc["path"], loc.get("line"), addr), ""]
    o += ["## 2. The code", ""]
    if loc and loc["how"] == CITED:
        body = loc["lines"][loc["start"] - 1:loc["end"]]
        o += ["```rust"] + ["%d: %s" % (loc["start"] + k, s) for k, s in enumerate(body)] + ["```", ""]
        callers = callers_of(loc["name"], loc["path"], repo)
        o += ["Callers of `%s` in crates/ (a text search for `%s(`, not a call graph):" % (loc["name"], loc["name"]), ""]
        o += ["- " + c for c in callers[:MAX_CALLERS]] or ["- (none found)"]
        if len(callers) > MAX_CALLERS:
            o += ["- ... %d more" % (len(callers) - MAX_CALLERS)]
        o += [""]
    else:
        o += ["(no fn cites this address: read the file the location names)", ""]
    diffs = (answer or {}).get("differences") or []
    behavioural = [(n, d) for n, d in enumerate(diffs, 1) if d.get("kind") != "structural"]
    o += ["## 3. What to fetch", "", "### Differences and their disassembly", ""]
    for n, d in behavioural:
        o += ["#### %s#%d at %s: %s" % (addr, n, d.get("vanilla_address"), d.get("what")), "",
              "- Observable: %s" % d.get("observable"), "- Vanilla: %s" % d.get("vanilla"), "- Paragon: %s" % d.get("paragon"),
              "- Fix: %s" % d.get("fix"), ""]
        ins = None
        try:
            ins = int(str(d.get("vanilla_address", "")).split()[0], 16)
        except (ValueError, IndexError):
            pass
        win = disasm_window((facts_val or {}).get("disassembly"), ins) if ins is not None else None
        o += ["```"] + (win or ["(no disassembly line at %s in the facts store)" % d.get("vanilla_address")]) + ["```", ""]
    if not behavioural:
        o += ["(no behavioural differences)", ""]
    o += ["### Call sites of ported callees", "",
          "A callee the code already cites is ported; where the fix calls one, cite the exe's CALL below (`chain.py calls`).", ""]
    shown = 0
    for c in (answer or {}).get("callees") or []:
        try:
            ca = int(c["address"], 16)
        except (KeyError, ValueError):
            continue
        if ca not in citations:
            continue
        o += ["- %s%s:" % (c["address"], " (reached when %s)" % c["reached_when"] if c.get("reached_when") else "")]
        o += ["  - " + s for s in calls_text(c["address"], facts_dir)]
        shown += 1
    if not shown:
        o += ["(no callee of this function is cited in crates/ yet)"]
    o += ["", "### Existing tests naming it", ""]
    names = [(name or "").split("::")[-1], loc["name"] if loc and loc.get("name") else None]
    found = tests_naming(names, a, repo)
    o += ["- " + t for t in found[:30]] or ["(none: write the first)"]
    o += ["", "## 4. Done looks like", ""]
    for n, d in behavioural:
        o += ["- %s#%d: cite %s on the line you change." % (addr, n, d.get("vanilla_address"))]
    tf = tests_home(found) or (module_tests_home(loc["path"], repo) if loc else None)
    mod = module_of(loc["path"])[1] if loc else None
    o += ["- Test: one per rule, named for the exe function, through the public API, in %s." %
          (tf or "a new file crates/core/tests/%s.rs: no test file tests this module yet" % (mod or "<module>")), ""]
    return "\n".join(o)
