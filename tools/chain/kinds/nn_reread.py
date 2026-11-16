"""nn_reread.py plan | gather <group> | fn <addr> [lines] | record <group> <result.json> | apply: the not-needed re-read kind's
ends (.claude/skills/nn-reread-pipeline/SKILL.md).

The ledger's `not-needed` rows were decided in 2026-11-05's triage, many by class or by name, and no audit reads them
(port.py's decided() skips them). This kind reads each against its stored decompile and says whether the label holds.

plan [--strata S1 S6a ...] [--size 30] [--second-every 20] [--from FILE]: the overseer's grouping (FILE, its
  overseer_nn_strata.json: one row a function, `stratum` its group) cut into groups of `size` in its order, kept in
  GROUPS beside the queue, the group ids printed for `drive.py add nn-reread`. The plan's first group and every
  `second-every`-th after it are also given to a second reader (`<group>.b`), so the readers' disagreement can be
  counted; 0 gives none. FILE is read here
  once; nothing at run time reads it.
gather <group>: the group's functions for the reader: address, name, subsystem, the ledger's reason, size.
fn <addr> [lines]: one function's stored decompile, trimmed (callers and callees first): the reader's tool.
record <group> <result.json>: the reader's verdicts appended to CSV, one row a function, each once per reader; a
  function the answer left out is recorded `unsure`.
apply [--csv FILE]: the CSV's verdicts into dev/ledger_notes.csv in one commit, not queued: `present` loses its note
  (decided() reads that file, so a row whose note stands is never audited), `scope` gets `scope:` at its note's head,
  `plumbing` and `left-out` keep theirs; `missing` and `unsure` are listed for the overseer and the keeper."""
import argparse
import csv
import json
import os
import re
import subprocess
import sys
import time

REPO = os.environ.get("PARAGON_REPO") or os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
HERE_DATA = os.path.dirname(os.environ.get("DRIVE_QUEUE") or r"C:\project\scratch-tools\work_queue.jsonl")
GROUPS = os.environ.get("NN_REREAD_GROUPS") or os.path.join(HERE_DATA, "nn_reread_groups.json")
CSV = os.environ.get("NN_REREAD_CSV") or os.path.join(HERE_DATA, "nn_reread.csv")
FACTS = os.path.join(os.environ.get("CHAIN_CACHE") or os.path.join(os.environ.get("LOCALAPPDATA", ""), "paragon-chain"), "facts")
STRATA = os.path.join(os.environ.get("TEMP", ""), "overseer_nn_strata.json")
NOTES = os.path.join(REPO, "dev", "ledger_notes.csv")
COLUMNS = ["gog", "name", "stratum", "verdict", "does", "where", "why", "reader", "session"]
VERDICTS = ("plumbing", "left-out", "present", "missing", "scope", "unsure")
SIZE = 30  # functions a session: the overseer's readers took about 100k tokens and three minutes for thirty
SECOND_EVERY = 20  # one group in twenty read twice: the readers' disagreement rate, counted once, then stopped
# Declarations Ghidra lists at a decompile's head, and its exception-frame noise: dropped so the reader sees the code.
NOISE = re.compile(r"\s+(undefined\d?|int|uint|void|char|float|double|bool|byte|ushort|short|code|longlong|ulonglong|wchar_t)"
                   r"\s*\**\s*\w+;$")


def sh(*cmd, cwd=None):
    p = subprocess.run(cmd, cwd=cwd or REPO, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=300)
    return p.returncode, (p.stdout or "") + (p.stderr or "")


def load_groups():
    return json.load(open(GROUPS, encoding="utf-8")) if os.path.exists(GROUPS) else {}


def write(path, text):
    with open(path + ".tmp", "w", encoding="utf-8", newline="") as f:
        f.write(text)
    os.replace(path + ".tmp", path)


def plan(strata, size, second_every, source):
    """Groups of `size` for each stratum asked (by its code, `S1` for `S1 constructor doing work`), in the file's order,
    kept in GROUPS (a group already made is kept as it is); the ids printed, second readers' after their group's."""
    rows = json.load(open(source, encoding="utf-8"))
    groups = load_groups()
    out, made = [], 0
    for code in strata:
        mine = [r for r in rows if r["stratum"].split()[0] == code]
        for n in range(0, len(mine), size):
            g = "%s-%03d" % (code, n // size + 1)
            groups.setdefault(g, {"stratum": mine[n]["stratum"], "rows": [
                {k: r.get(k) for k in ("gog", "name", "subsystem", "reason", "ins")} for r in mine[n:n + size]]})
            out.append(g)
            # Counted over the whole plan, from its first group: a stratum of fewer than `second_every` groups (S1 has
            # eight) is still measured once.
            if second_every and made % second_every == 0:
                out.append(g + ".b")
            made += 1
    write(GROUPS, json.dumps(groups, indent=1))
    return out


def group_of(payload):
    """(group, reader): `S1-007.b` is group S1-007's second reader."""
    g, _, b = payload.partition(".")
    return g, b or "a"


def gather(payload):
    g, _ = group_of(payload)
    grp = load_groups().get(g)
    if not grp:
        sys.exit("no group %s in %s: `nn_reread.py plan` makes them" % (g, GROUPS))
    lines = ["files:", "", "# Group %s (%s): %d functions" % (g, grp["stratum"], len(grp["rows"])), ""]
    for r in grp["rows"]:
        lines.append("- `%s` %s (%s, %s instructions). The ledger's reason: %s" % (
            r["gog"], r["name"], r.get("subsystem") or "?", r.get("ins") if r.get("ins") is not None else "?", r.get("reason") or ""))
    return "\n".join(lines)


def fn(addr, limit):
    p = os.path.join(FACTS, "0x%08X.json" % int(addr, 16))
    if not os.path.exists(p):
        return "no stored record for %s" % addr
    f = json.load(open(p, encoding="utf-8"))["value"]
    if not f:
        return "%s: no function begins here" % addr
    body = (f.get("decompile") or "").split("\n\n\n", 1)[-1]
    lines = [l for l in body.splitlines() if l.strip() and not NOISE.match(l) and "unaff_FS_OFFSET" not in l
             and "__security_cookie" not in l and "pcStack_" not in l]
    head = ["%s %s: %s instructions; callers: %s" % (f["address"], f["name"], f.get("instructions"), ", ".join(
                "%s %s" % (c["address"], c["name"]) for c in (f.get("callers") or [])[:6])),
            "callees: %s" % ", ".join(sorted({c["name"] for c in f.get("callees") or []}))[:900]]
    more = ["... %d more lines" % (len(lines) - limit)] if len(lines) > limit else []
    return "\n".join(head + [l[:200] for l in lines[:limit]] + more)


def recorded():
    """(gog, reader) pairs already in the CSV."""
    if not os.path.exists(CSV):
        return set()
    return {(r["gog"].lower(), r["reader"]) for r in csv.DictReader(open(CSV, encoding="utf-8", newline=""))}


class Lock:
    """The CSV's lock: the run records its readers' groups from several threads at once (drive.py's investigate)."""

    def __enter__(self):
        for _ in range(600):
            try:
                os.mkdir(CSV + ".lock")
                return self
            except FileExistsError:
                time.sleep(0.1)
        sys.exit("the CSV's lock %s.lock was held for a minute: a recorder died holding it?" % CSV)

    def __exit__(self, *_):
        os.rmdir(CSV + ".lock")


def record(payload, result):
    with Lock():
        write_rows(payload, result)


def write_rows(payload, result):
    g, reader = group_of(payload)
    grp = load_groups()[g]
    answer = json.load(open(result, encoding="utf-8")).get("answer") or {}
    said = {r.get("gog", "").lower(): r for r in answer.get("rows") or []}
    have = recorded()
    new = not os.path.exists(CSV)
    with open(CSV, "a", encoding="utf-8", newline="") as f:
        w = csv.DictWriter(f, COLUMNS)
        if new:
            w.writeheader()
        for r in grp["rows"]:
            gog = r["gog"].lower()
            if (gog, reader) in have:
                continue
            a = said.get(gog) or {"verdict": "unsure", "does": "", "where": "", "why": "the reader gave no verdict for it"}
            v = a.get("verdict") if a.get("verdict") in VERDICTS else "unsure"
            w.writerow({"gog": gog, "name": r["name"], "stratum": grp["stratum"].split()[0], "verdict": v,
                        "does": " ".join((a.get("does") or "").split()), "where": " ".join((a.get("where") or "").split()),
                        "why": " ".join((a.get("why") or "").split()), "reader": reader, "session": payload})
    print("%s: %d verdicts" % (payload, len(grp["rows"])))


def apply(path):
    """The CSV's first reader's verdicts into dev/ledger_notes.csv, one commit (not queued). What to read by hand."""
    rows = [r for r in csv.DictReader(open(path, encoding="utf-8", newline="")) if r["reader"] == "a"]
    verdict = {int(r["gog"], 16): r for r in rows}
    text = open(NOTES, encoding="utf-8", newline="").read()
    nl = "\r\n" if "\r\n" in text else "\n"
    lines = text.splitlines()
    out, dropped, scoped = [lines[0]], 0, 0
    for raw in lines[1:]:
        gog, decision, note = next(csv.reader([raw]))[:3]
        r = verdict.get(int(gog, 16)) if decision == "not-needed" else None
        if r and r["verdict"] == "present":
            dropped += 1
            continue
        if r and r["verdict"] == "scope" and not note.startswith("scope:"):
            raw = '%s,%s,"%s"' % (gog, decision, ("scope: " + note).replace('"', '""'))  # the file's own form: the note quoted
            scoped += 1
        out.append(raw)  # every other line as it was, byte for byte
    write(NOTES, nl.join(out) + nl)
    if dropped or scoped:
        sh("git", "add", "dev/ledger_notes.csv")
        sh("git", "commit", "-q", "-m", "Ledger: the not-needed re-read's verdicts: %d notes of present rows removed (now cited "
           "and audited), %d marked scope:" % (dropped, scoped))
    left = [r for r in rows if r["verdict"] in ("missing", "unsure")]
    print("removed %d, scoped %d; for the overseer and the keeper to read, %d:" % (dropped, scoped, len(left)))
    for r in left:
        print("  %s %s %s: %s" % (r["verdict"], r["gog"], r["name"], r["why"][:200]))


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sp = ap.add_subparsers(dest="cmd", required=True)
    p = sp.add_parser("plan")
    p.add_argument("--strata", nargs="+", default=["S1"])
    p.add_argument("--size", type=int, default=SIZE)
    p.add_argument("--second-every", type=int, default=SECOND_EVERY)
    p.add_argument("--from", dest="source", default=STRATA)
    sp.add_parser("gather").add_argument("group")
    p = sp.add_parser("fn")
    p.add_argument("addr")
    p.add_argument("lines", nargs="?", type=int, default=300)
    p = sp.add_parser("record")
    p.add_argument("group")
    p.add_argument("result")
    sp.add_parser("apply").add_argument("--csv", default=CSV)
    a = ap.parse_args()
    if a.cmd == "plan":
        print(" ".join(plan(a.strata, a.size, a.second_every, a.source)))
    elif a.cmd == "gather":
        print(gather(a.group))
    elif a.cmd == "fn":
        print(fn(a.addr, a.lines))
    elif a.cmd == "record":
        record(a.group, a.result)
    else:
        apply(a.csv)


if __name__ == "__main__":
    main()
