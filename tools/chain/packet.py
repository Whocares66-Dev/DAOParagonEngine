"""packet.py <addr>...: everything a porter needs for an exe function (the Rust is the tree's it is run in), printed as one Markdown text.

The function's whole decompile and disassembly, its small callees' listings, its callers, and every Rust fn in crates/
that cites the address (the whole fn, rustfmt's indentation giving its end). From the facts store ($CHAIN_CACHE, else
%LOCALAPPDATA%\\paragon-chain\\facts), which holds Ghidra's output for every function. Nothing here is a summary."""
import json
import os
import re
import subprocess
import sys

CACHE = os.environ.get("CHAIN_CACHE") or os.path.join(os.environ.get("LOCALAPPDATA", ""), "paragon-chain")
FN = re.compile(r"^(\s*)(?:pub(?:\([^)]*\))?\s+)?(?:(?:const|async|unsafe)\s+)*fn\s+\w+")
SMALL = 12  # instructions: a callee this short is listed whole
AROUND = 12  # lines each side of a citation that is not inside a fn
WHOLE = 3  # the Rust fns citing the function that are shown whole; the rest are references
PLUMBING = re.compile(r"(operator_|_|std::|stdext::|ECString::|ECBase::|SmartData::|General::SafePointer|Stub::|mem(set|cpy|move)|str|wcs)")


def facts(addr):
    p = os.path.join(CACHE, "facts", "0x%08X.json" % int(addr, 16))
    return json.load(open(p, encoding="utf-8"))["value"] if os.path.exists(p) else None


# Ghidra (12.1.4, x86:LE:32) prints `d8 c9` (ST0 = ST0 * ST1) and `dc c9` (ST1 = ST1 * ST0) both as "FMUL ST1"; FADD,
# FSUB and FDIV show both operands (seen at 0x007C9AAF and 0x007C9782). An expression traced through such a line can come
# out wrong (0x007E6AC3 did): it is marked.
X87_UNSHOWN = re.compile(r"(?m)^([0-9a-f]{8}: FMUL ST\d)\s*$")


def strip(text):
    """Ghidra's text without the tool's own banner lines, its two-way x87 lines marked."""
    text = "\n".join(l for l in (text or "").splitlines() if not l.startswith("[Context]")).strip()
    return X87_UNSHOWN.sub(r"\1    ; destination not shown (ST0 or STn): take this expression from the decompile", text)


def enclosing_fn(lines, i):
    """(first, last) line indexes of the fn item holding or following line i (its doc and attributes included), or None."""
    j = i
    while j < len(lines) and lines[j].lstrip().startswith(("///", "#[", "//")):  # a citation in the doc: the fn is below
        j += 1
    j = min(j, len(lines) - 1)  # comments to the file's end: there is no fn below, look above
    while j >= 0 and not FN.match(lines[j]):
        j -= 1
    if j < 0:
        return None
    indent = FN.match(lines[j]).group(1)
    end = j
    while end < len(lines) and lines[end].rstrip() != indent + "}" and not (end == j and lines[j].rstrip().endswith(";")):
        end += 1
    if end < i:  # the fn found above ends before the citation: the citation is not in a fn
        return None
    start = j
    while start > 0 and lines[start - 1].lstrip().startswith(("///", "#[")):
        start -= 1
    return start, min(end, len(lines) - 1)


def rust(addr, repo):
    """Each Rust fn under crates/ citing the address: [(path, first line number, text)], whole fns, each once."""
    n = int(addr, 16)
    pat = "0x0*%X([^0-9A-Za-z_]|$)" % n
    hits = subprocess.run(["git", "-C", repo, "grep", "-n", "-I", "-i", "-E", pat, "--", "crates"],
                          capture_output=True).stdout.decode("utf-8", "replace").splitlines()
    out, seen, loose = [], set(), []
    for h in hits:
        path, line, _ = h.split(":", 2)
        lines = open(os.path.join(repo, path), encoding="utf-8").read().splitlines()
        span = enclosing_fn(lines, int(line) - 1)
        if span is None:  # cited in a table, a const or a module's doc: the lines round it
            i = int(line) - 1
            loose.append((path, max(1, i - AROUND + 1), "\n".join(lines[max(0, i - AROUND):i + AROUND + 1])))
        elif (path, span) not in seen:
            seen.add((path, span))
            out.append((path, span[0] + 1, "\n".join(lines[span[0]:span[1] + 1])))
    return out, loose


_SLOTS = {}


def virtual_targets(f):
    """Each indirect call site of the function with what its vtable slot holds, from the slots Ghidra has been asked for
    before ($CHAIN_CACHE/slots): the function's own class first, then other classes with that slot."""
    if not _SLOTS:
        d = os.path.join(CACHE, "slots")
        for name in os.listdir(d) if os.path.isdir(d) else []:
            v = json.load(open(os.path.join(d, name), encoding="utf-8"))["value"]
            if v.get("function"):
                _SLOTS.setdefault(v["slot"], []).append((v["label"].split("::vftable")[0], v["function"], v["name"]))
    cls, out = f["name"].rsplit("::", 1)[0], []
    for s in f.get("indirect") or []:
        # The slot is in the call itself (`CALL dword ptr [EDX + 0x48]`) or in the load of the register it calls or
        # jumps to. A call through a fixed address (an import) or through a register loaded some other way has none.
        reg = re.match(r"(?:CALL|JMP) (\w+)$", s["ins"])
        m = re.search(r"\[\w+ \+ (0x[0-9a-f]+)\]", s["ins"], re.I)
        if reg and not m:
            load = r"MOV %s,dword ptr \[\w+ \+ (0x[0-9a-f]+)\]" % reg.group(1)
            m = next((m for t in s.get("prev") or [] for m in [re.match(load, t, re.I)] if m), None)
        found = [c for c in _SLOTS.get(int(m.group(1), 16), []) if c[0] == cls] if m else []
        out.append(("- %s %s%s: %s" % (s["site"], s["ins"], " (slot +%s)" % m.group(1) if m else "",
                                       "; ".join("if the object is a %s, %s %s" % c for c in found) or "not resolved here: read the object's class from the code"),
                    [(c[1], c[2]) for c in found]))
    return out


def where(addr, repo):
    """Where Paragon's Rust cites an exe function, as `path:line` references, a few of them."""
    fns, loose = rust(addr, repo)
    refs = ["%s:%d" % (path, line) for path, line, _ in fns + loose]
    return ", ".join(refs[:WHOLE]) + (" and %d more" % (len(refs) - WHOLE) if len(refs) > WHOLE else "") if refs else "nowhere in crates/"


def packet(addr, repo):
    """What the port cannot be done without, whole: the function's decompile and disassembly, and the Rust that stands
    for it. Everything else is a reference the agent opens when its answer depends on it: each callee's code by its
    file in the facts folder, and Paragon's Rust for it by path and line."""
    f = facts(addr)
    if f is None:
        sys.exit("%s: not in the facts store" % addr)
    o = ["# %s %s" % (f["address"], f["name"]), "", "## Decompile (Ghidra)", "", "```c", strip(f["decompile"]), "```", "",
         "## Disassembly (the authority where the two disagree)", "", "```", strip(f["disassembly"]), "```", "",
         "## Paragon's Rust citing %s" % f["address"], ""]
    fns, loose = rust(addr, repo)
    for path, line, text in fns[:WHOLE]:
        o += ["### %s:%d" % (path, line), "", "```rust", text, "```", ""]
    for path, line, text in loose[:WHOLE]:
        o += ["### %s:%d (cited outside a fn)" % (path, line), "", "```rust", text, "```", ""]
    rest = ["%s:%d" % (path, line) for path, line, _ in fns[WHOLE:] + loose[WHOLE:]]
    o += (["Also cited at: " + ", ".join(rest), ""] if rest else []) + ([] if fns or loose else ["None: the function is not ported.", ""])
    virtual = virtual_targets(f)
    o += ["## Virtual calls (read from the disassembly which object each is called on)", ""] + [v[0] for v in virtual] + [""]
    called = [(c["address"], c["name"], c.get("instructions") or 0, c.get("listing")) for c in f.get("callees") or []]
    called += [(a, n, (facts(a) or {}).get("instructions") or 0, None) for v in virtual for a, n in v[1]]
    o += ["## What it calls (Paragon's Rust for each is at the path given)", ""]
    for a, name, n, listing in called:
        if not re.fullmatch(r"0x[0-9a-fA-F]+", a):  # an import: named by its library, with no code in the exe to read
            o.append("- %s: an import (a library's function, not the exe's code)" % name)
        elif PLUMBING.match(name):
            o.append("- %s %s: plumbing" % (a, name))
        elif listing and n <= SMALL:  # a few instructions: shorter to show than to point at
            o += ["- %s %s, Rust: %s" % (a, name, where(a, repo)), "  ```"] + ["  " + l for l in listing] + ["  ```"]
        else:
            o.append("- %s %s (%d instructions), Rust: %s" % (a, name, n, where(a, repo)))
    o += ["", "## Callers", ""] + ["- %s %s" % (c.get("address"), c.get("name")) if isinstance(c, dict) else "- %s" % c
                                    for c in (f.get("callers") or [])[:40]]
    return "\n".join(o) + "\n"


if __name__ == "__main__":
    # The Rust shown is the tree's the command is run in (an agent's worktree), or this file's.
    repo = os.getcwd() if os.path.isdir("crates") else os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    for a in sys.argv[1:]:  # several addresses at once: agents asked for a function's callees in one go
        print(packet(a, repo) if facts(a) else "# %s: not in the facts store (no function begins there)\n" % a)
