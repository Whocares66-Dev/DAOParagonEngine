"""resolve_appends.py <file>...: a cherry-pick's conflicts resolved only where both sides purely added lines.

The cherry-pick must run under `-c merge.conflictStyle=diff3`, so each conflict carries its base section (`|||||||`).
A conflict is a pure append when that base section is empty: neither side changed or deleted a line that was there.
Then both sides are kept, ours first (a Rust side that opens more braces than it closes gets its block closed before the
other side). A base with any text is an edit on one side or both, and exits 1 for a person: keeping both would quietly
restore the old line beside the new one. So does a Rust conflict whose two sides each define an item of the same name
at their outermost level: kept, the two would not compile, and the train would drop the whole batch for it (two
batches' fixtures in one test module, train 010304).

Only tests and dev/ledger_notes.csv are resolved at all: a test file (crates/*/tests/*.rs, a tests.rs), and in any other
Rust file under crates the conflicts inside its test module, where two batches each added their function's tests; one
in the code above it exits 1. Any other file exits 2 and nothing is touched. The ledger is re-sorted, and an address
with two different rows exits 1."""
import os
import re
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from port import split_tests

files = sys.argv[1:]
LEDGER = "dev/ledger_notes.csv"
TEST = re.compile(r"^crates/[^/]+/tests/.*\.rs$|(^|/)tests\.rs$")
SOURCE = re.compile(r"^crates/.*\.rs$")
if not files or not all(SOURCE.search(f) or f == LEDGER for f in files):
    print("not resolvable here: %s" % " ".join(f for f in files if not (SOURCE.search(f) or f == LEDGER)))
    sys.exit(2)
PAT = re.compile(r"^<<<<<<< [^\n]*\r?\n(.*?)^\|\|\|\|\|\|\| [^\n]*\r?\n(.*?)^=======\r?\n(.*?)^>>>>>>> [^\n]*\r?\n",
                 re.S | re.M)
ITEM = re.compile(r"^( *)(?:pub(?:\([^)]*\))? +)?(?:const|static|fn|struct|enum|type|mod|trait) +(\w+)", re.M)


def defined(side):
    """The names of the items a side adds at its outermost level (its least indented items)."""
    found = ITEM.findall(side)
    least = min((len(indent) for indent, _ in found), default=0)
    return {name for indent, name in found if len(indent) == least}


texts = {}
for rel in files:
    s = open(rel, encoding="utf-8", newline="").read()
    if "<<<<<<< " in s and "||||||| " not in s:
        print("%s: no base section; run the cherry-pick with -c merge.conflictStyle=diff3" % rel)
        sys.exit(1)
    nl = "\r\n" if "\r\n" in s else "\n"
    edits = [m for m in PAT.finditer(s) if m.group(2).strip()]
    if edits:
        print("%s: %d conflict(s) change or delete existing lines; a person resolves them" % (rel, len(edits)))
        sys.exit(1)
    if rel != LEDGER and not TEST.search(rel):
        code = [m for m in PAT.finditer(s) if not split_tests(s[:m.start()].replace("\r\n", "\n"))[1]]
        if code:
            print("%s: %d conflict(s) in its code, above its test module; a person resolves them" % (rel, len(code)))
            sys.exit(1)
    twice = sorted({n for m in PAT.finditer(s) for n in defined(m.group(1)) & defined(m.group(3))}) if rel.endswith(".rs") else []
    if twice:
        print("%s: both sides define %s; a person resolves them" % (rel, ", ".join(twice[:6])))
        sys.exit(1)

    def both(m, rel=rel, nl=nl):
        ours, theirs = m.group(1), m.group(3)
        if rel.endswith(".rs") and ours.count("{") > ours.count("}"):
            ours += "}" + nl + nl
        return ours + theirs

    s = PAT.sub(both, s)
    if re.search(r"^(<<<<<<<|\|\|\|\|\|\|\||=======|>>>>>>>)", s, re.M):
        print("unresolved markers left in", rel)
        sys.exit(1)
    if rel == LEDGER:
        lines = s.split(nl)
        head, body = lines[0], sorted({l for l in lines[1:] if l}, key=lambda l: l.split(",", 1)[0].lower())
        addrs = [l.split(",", 1)[0].lower() for l in body]
        dups = sorted({a for a in addrs if addrs.count(a) > 1})
        if dups:
            print("ledger: two different rows for %s; a person merges them" % ", ".join(dups))
            sys.exit(1)
        s = nl.join([head] + body) + nl
    texts[rel] = s
for rel, s in texts.items():  # nothing is written unless every file resolves
    with open(rel + ".tmp", "w", encoding="utf-8", newline="") as f:
        f.write(s)
    os.replace(rel + ".tmp", rel)
    subprocess.run(["git", "add", rel], check=True)
    print("kept both sides (pure appends):", rel)
