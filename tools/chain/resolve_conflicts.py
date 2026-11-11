"""Resolve a cherry-pick's real conflicts with one agent, for the gate (after resolve_appends.py declines).

resolve_conflicts.py <worktree> [--ours REV] [--theirs REV] [--note FILE] [--model sonnet] [--max-turns 30]
                     [--claude CMD] [--dry-run]

What it gives the agent, for every diff3 conflict block in the worktree's unmerged files (the cherry-pick must have run
under `-c merge.conflictStyle=diff3`):
- the block's base, ours and theirs, and 30 lines of code around it;
- both commits' messages (ours: HEAD, theirs: CHERRY_PICK_HEAD unless given);
- the stored exe reading (%LOCALAPPDATA%\\paragon-chain\\exe) of every function an address in the blocks or their
  context falls in.
The agent answers by a fixed JSON schema: resolved or not, why, and the merged text for each block. It edits no file:
this script splices each block's text in place of its markers, so nothing outside the markers can change. Exit 0 with
the files resolved and staged and the note written ("conflict in <files> resolved: <why>"); exit 1 with the files
untouched if the agent couldn't reconcile them or its answer didn't cover every block; exit 2 on bad input.
The gate's own checks (build, tests, check_readings, removed_citations, check_names) then judge the result."""
import argparse
import bisect
import csv
import json
import os
import re
import subprocess
import sys

ap = argparse.ArgumentParser()
ap.add_argument("worktree")
ap.add_argument("--ours", default="HEAD")
ap.add_argument("--theirs", default="CHERRY_PICK_HEAD")
ap.add_argument("--note")
ap.add_argument("--model", default="sonnet")
ap.add_argument("--max-turns", type=int, default=30)
ap.add_argument("--claude", default="claude", help="the CLI to call (a stub in tests)")
ap.add_argument("--dry-run", action="store_true", help="print the prompt and stop")
a = ap.parse_args()
WT = a.worktree
CACHE = os.environ.get("CHAIN_CACHE") or os.path.join(os.environ["LOCALAPPDATA"], "paragon-chain")
ADDRLIB = os.environ.get("ADDRLIB_CSV") or r"C:\project\DAOAddressLibrary\data\addresses.csv"
BLOCK = re.compile(r"<<<<<<< [^\r\n]*\r?\n(.*?)\|\|\|\|\|\|\|[^\r\n]*\r?\n(.*?)=======\r?\n(.*?)>>>>>>> [^\r\n]*(?:\r?\n|$)", re.S)
ADDR = re.compile(r"0x00[4-9A-Fa-f][0-9A-Fa-f]{5}\b")
SCHEMA = {
    "type": "object",
    "properties": {
        "resolved": {"type": "boolean"},
        "why": {"type": "string"},
        "blocks": {"type": "array", "items": {"type": "object", "properties": {
            "file": {"type": "string"}, "index": {"type": "integer"}, "text": {"type": "string"}},
            "required": ["file", "index", "text"]}},
    },
    "required": ["resolved", "why", "blocks"],
}
SYSTEM = """You resolve git merge conflicts in Paragon, a Rust and Bevy reimplementation of Dragon Age: Origins whose code
ports the game's exe function by function. Each conflict block shows base (what both sides started from), ours (the
branch being picked onto, usually newer master) and theirs (the commit being picked). Both sides were written from
readings of the exe; the readings are given.

Write, for every block, the merged text that keeps what both sides meant:
- If both sides port different exe functions into the same code (one side the script command's rule, the other the
  engine's), keep both rules: the one each caller's exe call site needs, as two functions where the readings say so.
- If both sides port the same exe function differently, follow the reading; where the readings don't settle which is
  right, don't guess: set resolved false and say why.
- Keep both sides' additions (tests, ledger rows, docs) unless one supersedes the other.
- Never drop an exe address citation either side has.
- Keep the names both sides already use: callers elsewhere depend on them. When you split one function into two,
  the one existing callers keep keeps its name; the new one is named after its exe function in snake case
  (CCObject::GetArea is get_area; a method may drop its class), and its doc begins with that exe name and
  address.
- Write only the text that replaces the block's markers. Match the surrounding code's style and indentation.
You may Read, Grep and Glob files in the worktree to see callers and context. Answer by the schema. If you can't
reconcile every block from the readings, set resolved false and give the reason; the batch then goes back to its owner."""


def git(*args):
    r = subprocess.run(["git", "-C", WT, *args], capture_output=True, text=True, encoding="utf-8", errors="replace")
    return r.stdout


def function_starts():
    starts, names = [], {}
    with open(ADDRLIB, encoding="utf-8") as f:
        for row in csv.reader(f):
            if len(row) > 4 and row[1] == "function" and row[4].startswith("0x"):
                a_ = int(row[4], 16)
                starts.append(a_)
                names[a_] = row[2]
    starts.sort()
    return starts, names


def reading(addr):
    p = os.path.join(CACHE, "exe", "0x%08X.json" % addr)
    if not os.path.isfile(p):
        return None
    try:
        r = json.load(open(p, encoding="utf-8"))
    except Exception:
        return None
    e = r.get("exe") or r
    parts = [e.get("summary", "")]
    for b in (e.get("branches") or [])[:40]:
        parts.append("  branch %s %s %s: %s -> %s" % (b.get("address"), b.get("operator"), b.get("operands"),
                                                     (b.get("condition") or "")[:160], (b.get("effect") or "")[:160]))
    return "\n".join(parts)[:6000]


unmerged = [f for f in git("diff", "--name-only", "--diff-filter=U").split() if f]
if not unmerged:
    print("no unmerged files")
    sys.exit(2)
blocks, texts = [], {}
for f in unmerged:
    s = open(os.path.join(WT, f), encoding="utf-8", newline="").read()
    texts[f] = s
    for i, m in enumerate(BLOCK.finditer(s)):
        before = s[:m.start()].split("\n")[-30:]
        after = s[m.end():].split("\n")[:30]
        blocks.append({"file": f, "index": i, "ours": m.group(1), "base": m.group(2), "theirs": m.group(3),
                       "before": "\n".join(before), "after": "\n".join(after)})
    if "<<<<<<<" in s and not any(b["file"] == f for b in blocks):
        print("%s: conflict markers without a base section; run the cherry-pick under -c merge.conflictStyle=diff3" % f)
        sys.exit(2)

starts, names = function_starts()
seen, readings = set(), []
for b in blocks:
    for t in (b["ours"], b["base"], b["theirs"], b["before"], b["after"]):
        for x in ADDR.findall(t):
            v = int(x, 16)
            k = bisect.bisect_right(starts, v) - 1
            if k < 0:
                continue
            fn = starts[k]
            if fn in seen:
                continue
            seen.add(fn)
            r = reading(fn)
            if r:
                readings.append("== 0x%08X %s\n%s" % (fn, names.get(fn, "?"), r))
msg = lambda rev: git("log", "-1", "--format=%h %B", rev).strip()
prompt = ["# Commits", "## ours (%s)" % a.ours, msg(a.ours), "## theirs (%s)" % a.theirs, msg(a.theirs), "# Conflict blocks"]
for b in blocks:
    prompt += ["## %s, block %d" % (b["file"], b["index"]), "### before", b["before"], "### base", b["base"],
               "### ours", b["ours"], "### theirs", b["theirs"], "### after", b["after"]]
prompt += ["# Exe readings of the functions cited", "\n\n".join(readings[:16]) or "(none stored)"]
prompt = "\n".join(prompt)
if a.dry_run:
    print(prompt)
    sys.exit(0)

def settled():
    """Whether the files are merged whatever the answer said: no markers left, and everything outside the original
    conflict blocks byte-identical (so only the blocks changed). Then they are staged."""
    for f in unmerged:
        now = open(os.path.join(WT, f), encoding="utf-8", newline="").read()
        if re.search(r"^(<<<<<<<|\|\|\|\|\|\|\||=======|>>>>>>>)", now, re.M):
            return False
        at = 0
        for k, part in enumerate(BLOCK.split(texts[f])[::4]):  # the text between blocks (split keeps 3 groups)
            if k == 0:
                if not now.startswith(part):
                    return False
                at = len(part)
                continue
            found = now.find(part, at)
            if found < 0:
                return False
            at = found + len(part)
        if not now.endswith(BLOCK.split(texts[f])[-1]):
            return False
    for f in unmerged:
        git("add", f)
    return True


def fail(why):
    if settled():
        line = "conflict in %s resolved (by the files, the answer said: %s)" % (", ".join(unmerged), why)
        if a.note:
            open(a.note, "w", encoding="utf-8").write(line + "\n")
        print("RESOLVED:", line)
        sys.exit(0)
    print("UNRESOLVED:", why)
    sys.exit(1)


cmd = [a.claude, "-p", "--output-format", "json", "--model", a.model, "--max-turns", str(a.max_turns),
       "--append-system-prompt", SYSTEM, "--json-schema", json.dumps(SCHEMA), "--allowedTools", "Read", "Grep", "Glob",
       "--disallowedTools", "Edit", "Write", "NotebookEdit", "Bash"]
p = subprocess.run(cmd, input=prompt, capture_output=True, text=True, encoding="utf-8", errors="replace", cwd=WT,
                   timeout=3600)
try:
    out = json.loads(p.stdout)
    ans = out.get("structured_output") or out.get("result")
    if isinstance(ans, str):
        ans = json.loads(ans)
except Exception:
    fail("no answer from the agent: " + (p.stderr or p.stdout)[-400:])
if not ans.get("resolved"):
    fail(ans.get("why", ""))
given = {(x["file"], x["index"]): x["text"] for x in ans.get("blocks", [])}
missing = [(b["file"], b["index"]) for b in blocks if (b["file"], b["index"]) not in given]
if missing:
    fail("the answer left blocks out: %s" % missing)
for f in unmerged:
    i = [-1]

    def splice(m):
        i[0] += 1
        t = given[(f, i[0])]
        end = m.group(0)[-2:] if m.group(0).endswith("\r\n") else m.group(0)[-1:] if m.group(0).endswith("\n") else ""
        return t if t.endswith(("\n", "\r\n")) or not end else t + end

    new = BLOCK.sub(splice, texts[f])
    if re.search(r"^(<<<<<<<|\|\|\|\|\|\|\||=======|>>>>>>>)", new, re.M):
        fail("markers left in " + f)
    texts[f] = new
for f in unmerged:
    path = os.path.join(WT, f)
    open(path + ".tmp", "w", encoding="utf-8", newline="").write(texts[f])
    os.replace(path + ".tmp", path)
    git("add", f)
line = "conflict in %s resolved: %s" % (", ".join(unmerged), ans.get("why", "").strip())
if a.note:
    open(a.note, "w", encoding="utf-8").write(line + "\n")
print("RESOLVED:", line)
