"""Writes dev/COVERAGE.md: the baseline's count by subsystem (dev/BASELINE.md, issue #27), and dev/exe_ledger.csv: every
function of the engine's own subsystems, one line each, with its state.

Each subsystem of the exe (DAOAddressLibrary's data/subsystems.csv), with:
- its functions, leaving out the pieces of exception handling (how=owner);
- how many are placed only through the call graph (callers, callees: leads, not evidence);
- how many are named in the address library;
- how many are read: their GOG address cited in a DAOLib note (at its origin/master), or the function named in a
  reconciled final of the systematic reading (#351; optional local input, see below);
- of those, how many are reconciled (named in such a final);
- how many are cited: their GOG address cited in Paragon's code (crates/, native/), as the code's rule (CLAUDE.md,
  "Read before port") has a port cite it. A citation alone does not say the whole function was carried over: a
  partial port cites it, and so does a comment that only names it (#497: CreateMainWindow 0x00416760 was cited and
  its full-screen part never ported);
- how many are ported: cited, and compared whole with the decompile by the port pipeline (dev/port_audits.csv, an
  outcome in COMPARED);
- Paragon's decision for it, where and why (dev/coverage.csv, kept by hand).

Each function's line in dev/exe_ledger.csv also takes a decision kept by hand in dev/ledger_notes.csv (gog, decision,
note; the user, 2026-11-05: where Bevy makes a function unnecessary, or a more idiomatic way stands for a
function-by-function translation, do that and say so in the ledger). Its decision is `replaced` (the behaviour is
Paragon's, done another way: by Bevy or by a design of our own; the note says how and where) or `not-needed` (engine
plumbing Paragon has no use for: Direct3D 9, the threaded driver, memory pools, the client/server split; the note
says why). A function compared whole is ported whatever the notes say; a decision stands over a bare citation (a
replaced function's caller often names it); the note is kept beside it in either case. A function cited but neither
compared nor decided is `cited`: the port pipeline's next audits (tools/chain/port.py list).

The buckets with nothing to decide (the C runtime and its kin, the linker's and the
compiler's) are counted on one line.

    python tools/coverage.py
    python tools/coverage.py --refresh-citations

The second command updates the engine rows of the checked-in baseline in place. It keeps the recorded IDs, names,
subsystems, and reconciled flags when the original reading files are unavailable or the address library has moved on.

The reconciled finals are local files, not in the repository: READINGS_DIR (default: the temp folder) holds
readings/*/final/*-names.tsv, lib-agent-final-*.tsv and lib-agent-2-c2/*-final.tsv, and
DAOLIB_FINALS (default C:/project/DAOLib-paragon/build/lib-agent-3-names/final) the DAOLib-side finals. Each row
starts with the function's ID, then its name. Any that are absent are skipped (read then means the notes alone).

The siblings are found beside this checkout unless DAOLIB_DIR and DAOADDR_DIR say otherwise.
"""

import argparse
import collections
import csv
import glob
import io
import os
import re
import subprocess
import sys
from pathlib import Path

if __package__:
    from . import check_ports
else:
    import check_ports

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LIB = os.environ.get("DAOLIB_DIR", os.path.join(HERE, "..", "DAOLib"))
ADDR = os.environ.get("DAOADDR_DIR", os.path.join(HERE, "..", "DAOAddressLibrary"))
REVISION = os.environ.get("DAOLIB_NOTES", "origin/master")

# Nothing to decide: not the engine's, nor a feature the game's data depends on.
NOTHING = ("ThirdParty:CRT", "ThirdParty:STL", "ThirdParty:ATL", "ThirdParty:NVAPI",
           "ThirdParty:AMDMultiGPU", "ThirdParty:LogitechLCD")
LEADS = ("callers", "callees")


def git(*args):
    out = subprocess.run(["git", "-C", LIB, *args], capture_output=True)
    return out.stdout.decode("utf-8", "replace") if out.returncode == 0 else None


def notes():
    """The addresses DAOLib's notes cite, in lower case."""
    hits = git("grep", "-hEo", "0x[0-9A-Fa-f]{8}", REVISION, "--", "dev/*.md")
    if not hits:
        sys.exit(f"No DAOLib addresses found at {LIB} ({REVISION}).")
    return set(hits.lower().splitlines())


def reconciled():
    """The IDs named in the systematic reading's reconciled finals (local files; absent ones are skipped)."""
    base = os.environ.get("READINGS_DIR", os.environ.get("TEMP", os.environ.get("TMPDIR", "/tmp")))
    lib3 = os.environ.get("DAOLIB_FINALS", r"C:\project\DAOLib-paragon\build\lib-agent-3-names\final")
    patterns = [os.path.join(base, "readings", "*", "final", "*-names.tsv"),
                os.path.join(base, "lib-agent-final-*.tsv"),
                os.path.join(base, "lib-agent-2-c2", "*-final.tsv"),
                os.path.join(lib3, "*.tsv")]
    ids, files = set(), 0
    for pattern in patterns:
        for path in glob.glob(pattern):
            files += 1
            with open(path, encoding="utf-8", errors="replace") as f:
                for line in f:
                    cols = line.rstrip("\n").split("\t")
                    if len(cols) >= 2 and cols[0].isdigit() and cols[1].strip():
                        ids.add(cols[0])
    return ids, files


def ported(root=HERE):
    """Prefer the unique port, then production citations, then test-only references."""
    cited, tests = {}, {}
    for top in ("crates", "native"):
        for directory, dirs, files in os.walk(os.path.join(root, top)):
            dirs[:] = sorted(d for d in dirs if d not in ("target", "build"))
            for name in sorted(files):
                if not name.endswith((".rs", ".cpp", ".h", ".inc", ".wesl", ".wgsl")):
                    continue
                path = os.path.join(directory, name)
                with open(path, encoding="utf-8", errors="replace") as f:
                    text = f.read()
                rel = os.path.relpath(path, root).replace(os.sep, "/")
                target = tests if check_ports.is_test_path(rel) else cited
                for match in re.finditer(r"(_?)0x([0-9A-Fa-f]{8})(?![0-9A-Fa-f])", text):
                    # Inline Rust tests also put the address in the function name.
                    dest = tests if match[1] else target
                    dest.setdefault("0x" + match[2].lower(), rel)
    for address, claims in check_ports.scan(root).items():
        if len(claims) == 1:
            cited[f"0x{address:08x}"] = claims[0][2].rsplit(":", 1)[0]
    return tests | cited


DECISIONS = ("replaced", "not-needed")

# The port pipeline's outcomes (tools/chain/port.py, write_record) that compared the whole function with its decompile
# and kept the result: `same`, the port already matched; `changed`, it was made to. `failed` and `cannot` are reverted
# out of their batch, so they leave the function as it was.
COMPARED = ("same", "changed")


def audits(path=None):
    """The GOG addresses, in lower case, that dev/port_audits.csv records compared whole (an outcome in COMPARED)."""
    path = path or os.path.join(HERE, "dev", "port_audits.csv")
    if not os.path.exists(path):
        return set()
    with open(path, encoding="utf-8") as f:
        return {r["gog"].strip().lower() for r in csv.DictReader(f) if r["outcome"].strip() in COMPARED}


def state(cited, compared, decided, read):
    """A function's state in the ledger: `cited` (Paragon's code names its address), `compared` (a port audit compared
    it whole), `decided` (its decision in dev/ledger_notes.csv, or None), `read` (a note or a reconciled final reads
    it)."""
    if cited and compared:
        return "ported"
    if decided:
        return decided
    if cited:
        return "cited"
    return "read" if read else "unread"


def ledger_notes():
    """dev/ledger_notes.csv: by GOG address in lower case, (decision, note), kept by hand."""
    path = os.path.join(HERE, "dev", "ledger_notes.csv")
    if not os.path.exists(path):
        return {}
    out = {}
    with open(path, encoding="utf-8") as f:
        for r in csv.DictReader(f):
            decision = r["decision"].strip()
            if decision == "left":
                # A difference left on purpose (keyed by its instruction or its function): the function's own state
                # stays what the code says, so it decides nothing here.
                continue
            if decision not in DECISIONS:
                sys.exit(f"dev/ledger_notes.csv: {r['gog']}: decision {decision!r} is not one of {DECISIONS}")
            out[r["gog"].strip().lower()] = (decision, r["note"].strip())
    return out


def write_ledger(path, ledger):
    with open(path, "w", encoding="utf-8", newline="") as f:
        out = csv.writer(f, lineterminator="\n")
        out.writerow(("subsystem", "gog", "id", "name", "state", "cited_in", "reconciled", "note"))
        out.writerows(ledger)


def evaluate(rows, code, compared, hand, cited):
    """Score each address once for both the engine ledger and the subsystem totals."""
    counts = collections.defaultdict(collections.Counter)
    ledger = []
    for subsystem, address, number, name, reviewed in rows:
        read = address in cited or reviewed
        decision, note = hand.get(address, (None, ""))
        status = state(address in code, address in compared, decision, read)
        count = counts[subsystem]
        count["functions"] += 1
        count["named"] += bool(name)
        count["read"] += read
        count["reconciled"] += reviewed
        count["cited"] += address in code
        count["ported"] += status == "ported"
        if ":" not in subsystem:
            if status in DECISIONS:
                count[status] += 1
            ledger.append((subsystem, address, number, name, status, code.get(address, ""),
                           "yes" if reviewed else "", note))
    return ledger, counts


def refresh_citations(dev, code, compared, hand, cited):
    """Re-evaluate the same engine addresses without changing the baseline population."""
    path = dev / "exe_ledger.csv"
    with path.open(encoding="utf-8", newline="") as f:
        rows = ((r["subsystem"], r["gog"], r["id"], r["name"], r["reconciled"] == "yes")
                for r in csv.DictReader(f))
        ledger, counts = evaluate(rows, code, compared, hand, cited)

    summary = dev / "COVERAGE.md"
    lines = summary.read_text(encoding="utf-8").splitlines(keepends=True)
    for i, line in enumerate(lines):
        fields = line.split(" | ")
        name = fields[0].removeprefix("| ")
        if name in counts:
            c = counts.pop(name)
            if int(fields[1]) != c["functions"]:
                sys.exit(f"Coverage and ledger disagree on the size of {name}")
            fields[4], fields[6], fields[7] = map(str, (c["read"], c["cited"], c["ported"]))
            lines[i] = " | ".join(fields)
    if counts:
        sys.exit(f"Missing coverage rows for {sorted(counts)}")
    write_ledger(path, ledger)
    summary.write_text("".join(lines), encoding="utf-8")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--refresh-citations", action="store_true", help="refresh the existing engine baseline")
    args = parser.parse_args()
    cited, code, compared, hand = notes(), ported(), audits(), ledger_notes()
    if args.refresh_citations:
        if not (code and compared and hand):
            sys.exit("Missing code citations, port audits or ledger notes")
        return refresh_citations(Path(HERE) / "dev", code, compared, hand, cited)
    with open(os.path.join(ADDR, "data", "addresses.csv"), encoding="utf-8") as f:
        rows = {r["id"]: r for r in csv.DictReader(f)}
    with open(os.path.join(ADDR, "data", "subsystems.csv"), encoding="utf-8") as f:
        placed = list(csv.DictReader(f))
    with open(os.path.join(HERE, "dev", "coverage.csv"), encoding="utf-8") as f:
        decisions = {r["subsystem"]: r for r in csv.DictReader(f)}
    final, nfiles = reconciled()
    baseline = []
    for p in placed:
        if p["how"] != "owner":
            row = rows.get(p["id"], {})
            baseline.append((p["subsystem"], row.get("gog-1.05", "").lower(), p["id"],
                             row.get("name", ""), p["id"] in final))
    ledger, count = evaluate(baseline, code, compared, hand, cited)
    for p in placed:
        if p["how"] in LEADS:
            count[p["subsystem"]]["leads"] += 1

    out = io.StringIO()
    w = out.write
    w("# Coverage: the engine by subsystem, and Paragon's decision for each\n\n")
    w("Written by `python tools/coverage.py` from DAOAddressLibrary's data/subsystems.csv and data/addresses.csv, "
      f"DAOLib's notes at its {REVISION}, and this repository's dev/coverage.csv (the decisions, kept by hand). "
      "See dev/BASELINE.md. Functions leave out the pieces of exception handling. Leads are placed only through "
      "the call graph, about 9 in 10 right. Read means the function's GOG address is cited in a DAOLib note, or the function is named in a reconciled final of the systematic reading (#351; the Reconciled column counts those, whether or not a note also cites them); cited, the address is cited in Paragon's code (a partial port or a passing mention counts); ported, cited and compared whole with the decompile by the port pipeline (dev/port_audits.csv). Each function's state is in dev/exe_ledger.csv. "
      "The script functions are counted on their own by `cargo run -p paragon-data --example coverage`.\n\n")
    w("Decisions: needed (not begun), partial, done, checked (against the game), replaced (by Paragon's or "
      "core's own means, the reason given), not needed (the reason given), deferred, undecided, to sort.\n\n")

    def table(names):
        w("| Subsystem | Functions | Leads | Named | Read | Reconciled | Cited | Ported | Decision | Where | Why |\n")
        w("|---|---:|---:|---:|---:|---:|---:|---:|---|---|---|\n")
        for name in names:
            c, d = count[name], decisions.get(name, {})
            w(f"| {name} | {c['functions']} | {c['leads']} | {c['named']} | {c['read']} | {c['reconciled']} | {c['cited']} | {c['ported']} | "
              f"{d.get('decision', '**undecided**')} | {d.get('where', '')} | {d.get('reason', '')} |\n")

    engine = sorted((n for n in count if ":" not in n), key=lambda n: -count[n]["functions"])
    third = sorted((n for n in count if n.startswith("ThirdParty:") and n not in NOTHING),
                   key=lambda n: -count[n]["functions"])
    rest = sorted(n for n in count if n not in engine and n not in third)
    w("## The engine's own\n\n")
    table(engine)
    w("\n## Libraries the game's data depends on\n\n")
    table(third)
    total = sum(count[n]["functions"] for n in rest)
    w(f"\n## Nothing to decide\n\n{total} functions: "
      + ", ".join(f"{n} {count[n]['functions']}" for n in rest) + ".\n")

    missing = sorted(set(decisions) - set(count))
    if missing:
        print("decisions for no subsystem:", ", ".join(missing), file=sys.stderr)
    with open(os.path.join(HERE, "dev", "COVERAGE.md"), "w", encoding="utf-8", newline="\n") as f:
        f.write(out.getvalue())
    # The ledger: the engine's own functions by subsystem and address, each unread, read (a DAOLib note cites it),
    # cited (Paragon's code cites it, at the file named), ported (cited and compared whole) or a hand decision.
    ledger.sort()
    write_ledger(Path(HERE) / "dev" / "exe_ledger.csv", ledger)
    e = [count[n] for n in engine if n != "unknown"]
    print(f"engine: {sum(c['functions'] for c in e)} functions, {sum(c['named'] for c in e)} named, "
          f"{sum(c['read'] for c in e)} read ({sum(c['reconciled'] for c in e)} reconciled, {nfiles} final files), {sum(c['cited'] for c in e)} cited, "
          f"{sum(c['ported'] for c in e)} ported", file=sys.stderr)


if __name__ == "__main__":
    main()
