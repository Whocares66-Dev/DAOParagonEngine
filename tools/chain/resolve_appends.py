"""resolve_appends.py <file>...: a cherry-pick's conflicts resolved only where both sides purely added lines.

The cherry-pick must run under `-c merge.conflictStyle=diff3`, so each conflict carries its base section (`|||||||`).
A conflict is a pure append when that base section is empty: neither side changed or deleted a line that was there.
Then both sides are kept, ours first (a Rust side that opens more braces than it closes gets its block closed before the
other side). A base with any text is an edit on one side or both, and exits 1 for a person: keeping both would quietly
restore the old line beside the new one (paragon-agent-2; the user: "Are we actually resolving conflicts properly").

Only test files (crates/*/tests/*.rs, a tests.rs) and dev/ledger_notes.csv and dev/inferences.csv are resolved at all; any other file exits 2
and nothing is touched. The ledger is re-sorted, and an address with two different rows exits 1; the inference register
(dev/inferences.csv) is merged by inferences.normalise: one row per file and statement, sorted."""
import os
import re
import subprocess
import sys

files = sys.argv[1:]
CSVS = ("dev/ledger_notes.csv", "dev/inferences.csv")
TEST = re.compile(r"^crates/[^/]+/tests/.*\.rs$|(^|/)tests\.rs$")
if not files or not all(TEST.search(f) or f in CSVS for f in files):
    print("not resolvable here: %s" % " ".join(f for f in files if not (TEST.search(f) or f in CSVS)))
    sys.exit(2)
PAT = re.compile(r"^<<<<<<< [^\n]*\r?\n(.*?)^\|\|\|\|\|\|\| [^\n]*\r?\n(.*?)^=======\r?\n(.*?)^>>>>>>> [^\n]*\r?\n",
                 re.S | re.M)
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

    def both(m, rel=rel, nl=nl):
        ours, theirs = m.group(1), m.group(3)
        if rel.endswith(".rs") and ours.count("{") > ours.count("}"):
            ours += "}" + nl + nl
        return ours + theirs

    s = PAT.sub(both, s)
    if re.search(r"^(<<<<<<<|\|\|\|\|\|\|\||=======|>>>>>>>)", s, re.M):
        print("unresolved markers left in", rel)
        sys.exit(1)
    if rel == "dev/ledger_notes.csv":
        lines = s.split(nl)
        head, body = lines[0], sorted({l for l in lines[1:] if l}, key=lambda l: l.split(",", 1)[0].lower())
        addrs = [l.split(",", 1)[0].lower() for l in body]
        dups = sorted({a for a in addrs if addrs.count(a) > 1})
        if dups:
            print("ledger: two different rows for %s; a person merges them" % ", ".join(dups))
            sys.exit(1)
        s = nl.join([head] + body) + nl
    if rel == "dev/inferences.csv":
        sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
        import inferences
        by_key = {}
        for r in inferences.parse(s):
            by_key[inferences.key(r["file"], r["statement"])] = r
        s = inferences.render(list(by_key.values()))
    texts[rel] = s
for rel, s in texts.items():  # nothing is written unless every file resolves
    with open(rel + ".tmp", "w", encoding="utf-8", newline="") as f:
        f.write(s)
    os.replace(rel + ".tmp", rel)
    subprocess.run(["git", "add", rel], check=True)
    print("kept both sides (pure appends):", rel)
