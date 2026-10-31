"""Writes dev/COVERAGE.md: the baseline's count by subsystem (dev/BASELINE.md, issue #27), and dev/exe_ledger.csv: every
function of the engine's own subsystems, one line each, with its state.

Each subsystem of the exe (DAOAddressLibrary's data/subsystems.csv), with:
- its functions, leaving out the pieces of exception handling (how=owner);
- how many are placed only through the call graph (callers, callees: leads, not evidence);
- how many are named in the address library;
- how many are read: their GOG address cited in a DAOLib note (at its origin/master);
- how many are ported: their GOG address cited in Paragon's code (crates/, native/), as the code's rule (CLAUDE.md,
  "Read before port") has a port cite it;
- Paragon's decision for it, where and why (dev/coverage.csv, kept by hand).

The buckets with nothing to decide (the C runtime and its kin, the linker's and the
compiler's) are counted on one line.

    python tools/coverage.py

The siblings are found beside this checkout unless DAOLIB_DIR and DAOADDR_DIR say otherwise.
"""

import collections
import csv
import io
import os
import re
import subprocess
import sys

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
    names = git("ls-tree", "-r", "--name-only", REVISION, "dev") or ""
    cited = set()
    for name in names.splitlines():
        if name.endswith(".md"):
            text = git("show", f"{REVISION}:{name}") or ""
            cited.update(a.lower() for a in re.findall(r"0x[0-9A-Fa-f]{8}", text))
    return cited


def ported():
    """The addresses Paragon's code cites, in lower case, each with the first file citing it."""
    cited = {}
    for top in ("crates", "native"):
        for root, dirs, files in os.walk(os.path.join(HERE, top)):
            dirs[:] = sorted(d for d in dirs if d not in ("target", "build"))
            for name in sorted(files):
                if not name.endswith((".rs", ".cpp", ".h", ".inc", ".wesl", ".wgsl")):
                    continue
                path = os.path.join(root, name)
                with open(path, encoding="utf-8", errors="replace") as f:
                    text = f.read()
                rel = os.path.relpath(path, HERE).replace(os.sep, "/")
                for a in re.findall(r"0x[0-9A-Fa-f]{8}", text):
                    cited.setdefault(a.lower(), rel)
    return cited


def main():
    with open(os.path.join(ADDR, "data", "addresses.csv"), encoding="utf-8") as f:
        rows = {r["id"]: r for r in csv.DictReader(f)}
    with open(os.path.join(ADDR, "data", "subsystems.csv"), encoding="utf-8") as f:
        placed = list(csv.DictReader(f))
    with open(os.path.join(HERE, "dev", "coverage.csv"), encoding="utf-8") as f:
        decisions = {r["subsystem"]: r for r in csv.DictReader(f)}
    cited = notes()
    code = ported()
    ledger = []

    count = collections.defaultdict(lambda: collections.Counter())
    for p in placed:
        if p["how"] == "owner":
            continue
        row = rows.get(p["id"], {})
        c = count[p["subsystem"]]
        c["functions"] += 1
        c["leads"] += p["how"] in LEADS
        c["named"] += bool(row.get("name"))
        address = row.get("gog-1.05", "").lower()
        c["read"] += address in cited
        c["ported"] += address in code
        if ":" not in p["subsystem"]:
            state = "ported" if address in code else "read" if address in cited else "unread"
            ledger.append((p["subsystem"], address, p["id"], row.get("name", ""), state, code.get(address, "")))

    out = io.StringIO()
    w = out.write
    w("# Coverage: the engine by subsystem, and Paragon's decision for each\n\n")
    w("Written by `python tools/coverage.py` from DAOAddressLibrary's data/subsystems.csv and data/addresses.csv, "
      f"DAOLib's notes at its {REVISION}, and this repository's dev/coverage.csv (the decisions, kept by hand). "
      "See dev/BASELINE.md. Functions leave out the pieces of exception handling. Leads are placed only through "
      "the call graph, about 9 in 10 right. Read means the function's GOG address is cited in a DAOLib note; ported, cited in Paragon's code. Each function's state is in dev/exe_ledger.csv. "
      "The script functions are counted on their own by `cargo run -p paragon-script --example coverage`.\n\n")
    w("Decisions: needed (not begun), partial, done, checked (against the game), replaced (by Paragon's or "
      "core's own means, the reason given), not needed (the reason given), deferred, undecided, to sort.\n\n")

    def table(names):
        w("| Subsystem | Functions | Leads | Named | Read | Ported | Decision | Where | Why |\n")
        w("|---|---:|---:|---:|---:|---:|---|---|---|\n")
        for name in names:
            c, d = count[name], decisions.get(name, {})
            w(f"| {name} | {c['functions']} | {c['leads']} | {c['named']} | {c['read']} | {c['ported']} | "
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
    # The ledger: the engine's own functions by subsystem and address, each unread, read (a DAOLib note cites it) or
    # ported (Paragon's code cites it, at the file named).
    ledger.sort()
    with open(os.path.join(HERE, "dev", "exe_ledger.csv"), "w", encoding="utf-8", newline="") as f:
        out_csv = csv.writer(f, lineterminator="\n")
        out_csv.writerow(("subsystem", "gog", "id", "name", "state", "cited_in"))
        out_csv.writerows(ledger)
    e = [count[n] for n in engine if n != "unknown"]
    print(f"engine: {sum(c['functions'] for c in e)} functions, {sum(c['named'] for c in e)} named, "
          f"{sum(c['read'] for c in e)} read, {sum(c['ported'] for c in e)} ported", file=sys.stderr)


if __name__ == "__main__":
    main()
