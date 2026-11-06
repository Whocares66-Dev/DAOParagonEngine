"""chain.py: a deterministic orchestrator that walks the exe's call graph and makes agents audit it one function at a
time, against Paragon's code, until nothing is left.

The script decides what exists (Ghidra's callees, resolved vtable targets) and whether an answer is complete; the agent
only reads one function and fills a fixed JSON answer (schema.json). An incomplete answer is sent back with what is
missing, up to --retries times, then marked failed. State lives in <run>/state.json, so a stopped run resumes.

    python chain.py new  <run> <addr> [<addr>...] [--scope Subsystem,...] [--paragon <commit>]
    python chain.py run  <run> [--workers 3] [--model opus] [--limit N]
    python chain.py status <run>
    python chain.py report <run>          # writes <run>/report.md: every difference, ranked; coverage counts

Paragon is read from a read-only snapshot of crates/ and native/ at a commit (git archive), so the answer's
file:line can be checked. The ledger (dev/exe_ledger.csv of that commit) gives each function's subsystem for --scope.
"""
import argparse
import concurrent.futures
import csv
import io
import json
import os
import re
import subprocess
import sys
import tarfile
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
# The repository is two folders up (tools/chain/); the siblings sit beside it, as CLAUDE.md lays them out.
REPO = os.environ.get("PARAGON_REPO") or os.path.dirname(os.path.dirname(HERE))
SIBLINGS = os.path.dirname(REPO)
DAOLIB_DEV = os.path.join(os.environ.get("DAOLIB_DIR") or os.path.join(SIBLINGS, "DAOLib"), "dev")
ADDRLIB = os.path.join(os.environ.get("ADDRLIB_DIR") or os.path.join(SIBLINGS, "DAOAddressLibrary"), "tools", "addrlib.py")
SCHEMA = os.path.join(HERE, "schema.json")
MCP = os.path.join(HERE, "ghidra-only.mcp.json")
LOCK = threading.Lock()

# Plumbing never worth an agent: the script marks these library without asking.
LIBRARY = re.compile(r"^(operator_|_|std::|ECString::|ECBase::|SmartData::|General::SafePointer|Stub::|CDataArrays::(Get|Set)|"
                     r"Clock::|memset|memcpy|strlen|wcs|__)")


def hexaddr(a):
    return "0x%08X" % int(str(a), 16)


# ---------------------------------------------------------------- ghidra facts (deterministic)

def ghidra():
    sys.path.insert(0, HERE)
    from ghidra_mcp import Ghidra
    return Ghidra()


FACTS = r"""
from ghidra.util.task import TaskMonitor
fm = currentProgram.getFunctionManager()
f = fm.getFunctionAt(toAddr(%r))
out = []
if f is None:
    out.append('NOFUNC')
else:
    out.append('NAME\t' + f.getName(True))
    for c in sorted(f.getCalledFunctions(TaskMonitor.DUMMY), key=lambda x: x.getEntryPoint().getOffset()):
        out.append('CALLEE\t0x%%08X\t%%s' %% (c.getEntryPoint().getOffset(), c.getName(True)))
    listing = currentProgram.getListing()
    for ins in listing.getInstructions(f.getBody(), True):
        if ins.getFlowType().isCall() and ins.getFlowType().isComputed():
            out.append('INDIRECT\t0x%%08X\t%%s' %% (ins.getAddress().getOffset(), ins.toString()))
print('\n'.join(out))
"""


def facts(g, addr):
    text = g.call("eval_python", script=FACTS % addr, timeout_seconds=300)
    name, callees, indirect = None, [], []
    for line in text.splitlines():
        parts = line.split("\t")
        if parts[0] == "NAME":
            name = parts[1]
        elif parts[0] == "CALLEE":
            callees.append({"address": parts[1], "name": parts[2]})
        elif parts[0] == "INDIRECT":
            indirect.append({"site": parts[1], "ins": parts[2]})
        elif line.strip() == "NOFUNC":
            return None
    decomp = g.call("get_code", function=addr, format="decompiler")
    disasm = g.call("get_code", function=addr, format="disassembly")
    return {"name": name, "callees": callees, "indirect": indirect, "decompile": decomp, "disassembly": disasm}


# ---------------------------------------------------------------- state

def load(run):
    with open(os.path.join(run, "state.json"), encoding="utf-8") as f:
        return json.load(f)


def save(run, state):
    path = os.path.join(run, "state.json")
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(state, f, indent=1)
    os.replace(tmp, path)


def ledger_subsystems(snapshot):
    path = os.path.join(snapshot, "dev", "exe_ledger.csv")
    out = {}
    if os.path.exists(path):
        for r in csv.DictReader(open(path, encoding="utf-8")):
            out[hexaddr(r["gog"])] = r["subsystem"]
    return out


def snapshot_paragon(run, commit):
    dest = os.path.join(run, "paragon")
    if os.path.isdir(dest):
        return dest
    data = subprocess.run(["git", "-C", REPO, "archive", "--format=tar", commit, "crates", "native", "dev/exe_ledger.csv",
                           "dev/ledger_notes.csv"], check=True, capture_output=True).stdout
    with tarfile.open(fileobj=io.BytesIO(data)) as t:
        t.extractall(dest)
    return dest


# ---------------------------------------------------------------- the agent

PROMPT = """You audit ONE function of Dragon Age: Origins' exe (DAOrigins.exe, GOG 1.05) against Paragon, its Rust port.

Function: {addr} {name}

1. Read it whole: its decompile and disassembly are below. Trust the disassembly where they disagree (wrong calling
   conventions, swapped parameters, and unnamed offset_0xN fields 4 bytes short have all fooled readers before). Use
   ghidra-dao (get_code, get_data_at, xrefs; get_task_status fetches an async result) for callees' bodies and for
   vtables. Read only; never rename or change anything in Ghidra.
2. Record every branch and condition, every field read or written (object, offset, name), in order.
3. Account for EVERY direct callee listed below in "callees" (descend / trivial / library, with a note). Do not skip one.
4. For every indirect call (listed below by site), resolve the slot from the vtables and give the target functions.
5. Find where Paragon does this function's work, in the snapshot at {snap} (crates/core is the rules, crates/paragon/src
   the app, native/ the C++ shim). Give file (relative to that folder) and line. Use Grep and Read. Paragon cites exe
   addresses in comments: grep for the address ({addr_lower}, and without leading zeros) and the name first.
6. Verdict: same / different / missing / not-needed. "same" only if conditions, order, data and timing all match.
   Every difference: what, vanilla (with address), Paragon (file:line), impact, fix.
7. "inferred" only for what the exe truly cannot tell you, each with what you tried. Reading more is always preferred.

DAOLib's notes ({daolib}) may help but have been wrong; the exe is the authority. Look names up with
`python {addrlib} lookup <addr|name>` if you need them.

Direct callees (from Ghidra; account for each):
{callees}

Indirect call sites (resolve each):
{indirect}

Decompile:
{decompile}

Disassembly:
{disassembly}
{retry}
Answer with the JSON object only."""


def ask(addr, node, snap, model, retry_text):
    callees = "\n".join("- %s %s" % (c["address"], c["name"]) for c in node["facts"]["callees"]) or "(none)"
    indirect = "\n".join("- %s %s" % (i["site"], i["ins"]) for i in node["facts"]["indirect"]) or "(none)"
    prompt = PROMPT.format(addr=addr, name=node["name"], snap=snap, addr_lower=addr.lower(), daolib=DAOLIB_DEV,
                           addrlib=ADDRLIB, callees=callees, indirect=indirect, retry=retry_text,
                           decompile=node["facts"].get("decompile", "")[:60000],
                           disassembly=node["facts"].get("disassembly", "")[:60000])
    cmd = ["claude", "-p", "--output-format", "json", "--model", model,
           "--json-schema", open(SCHEMA, encoding="utf-8").read(),
           "--mcp-config", MCP, "--strict-mcp-config",
           "--allowedTools", "mcp__ghidra-dao__get_code", "mcp__ghidra-dao__get_task_status",
           "mcp__ghidra-dao__xrefs", "mcp__ghidra-dao__get_data_at", "mcp__ghidra-dao__get_function_signature",
           "mcp__ghidra-dao__search_functions_by_name", "Read", "Grep", "Glob", "Bash(python " + ADDRLIB.replace("\\", "/") + ":*)",
           "--add-dir", snap, DAOLIB_DEV]
    p = subprocess.run(cmd, input=prompt, capture_output=True, text=True, encoding="utf-8", timeout=3600)
    if p.returncode != 0:
        raise RuntimeError("claude exit %d: %s" % (p.returncode, (p.stderr or p.stdout)[-2000:]))
    out = json.loads(p.stdout)
    result = out.get("structured_output") or out.get("result")
    if isinstance(result, str):
        result = json.loads(result)
    return result


# ---------------------------------------------------------------- the mechanical check

def check(addr, node, answer, snap):
    errors = []
    given = {c["address"].upper() for c in node["facts"]["callees"]}
    got = {hexaddr(c["address"]) .upper() for c in answer.get("callees", []) if re.match(r"0x[0-9a-fA-F]+$", c["address"])}
    missing = sorted(given - got)
    if missing:
        errors.append("These direct callees are not accounted for: " + ", ".join(missing))
    sites = {i["site"].upper() for i in node["facts"]["indirect"]}
    got_sites = {hexaddr(i["site"]).upper() for i in answer.get("indirect_calls", []) if re.match(r"0x[0-9a-fA-F]+$", i["site"])}
    if sites - got_sites:
        errors.append("These indirect call sites are not resolved: " + ", ".join(sorted(sites - got_sites)))
    for i in answer.get("indirect_calls", []):
        if not i["targets"]:
            errors.append("Indirect call %s has no targets; resolve the slot from the vtables." % i["site"])
    for p in answer.get("paragon", []):
        path = os.path.join(snap, p["file"].replace("/", os.sep))
        if not os.path.isfile(path):
            errors.append("Paragon file %s does not exist in the snapshot." % p["file"])
            continue
        n = sum(1 for _ in open(path, encoding="utf-8", errors="replace"))
        if not 1 <= p["line"] <= n:
            errors.append("%s has %d lines; line %d does not exist." % (p["file"], n, p["line"]))
    if re.search(r"not audited|could not be read|couldn.t read|unable to (read|decompile)", answer.get("summary", ""), re.I):
        errors.append("The summary says the function was not read. Read it: the decompile and disassembly are in the prompt.")
    v = answer.get("verdict")
    if v == "different" and not answer.get("differences"):
        errors.append("Verdict 'different' with no differences listed.")
    if v in ("same", "different") and not answer.get("paragon"):
        errors.append("Verdict '%s' needs the Paragon file:line that does the work." % v)
    if v in ("same", "not-needed") and answer.get("differences"):
        errors.append("Verdict '%s' but differences are listed: if any part differs, the verdict is 'different'." % v)
    if v == "not-needed" and not answer.get("paragon") and not re.search(r"\b(no caller|never called|nothing (calls|reads))\b",
                                                                        answer.get("summary", ""), re.I):
        errors.append("Verdict 'not-needed' needs evidence: the Paragon file:line that replaces it, or the summary showing "
                      "that nothing calls it (xrefs).")
    for d in answer.get("differences", []):
        if not re.search(r"0x[0-9a-fA-F]{6,8}", d["vanilla"]):
            errors.append("Difference '%s': its vanilla side cites no exe address." % d["what"][:60])
    for i in answer.get("inferred", []):
        if len(i.get("tried", "")) < 20:
            errors.append("Inferred '%s' says nothing of what was tried; read it instead." % i["what"][:60])
    for c in answer.get("callees", []):
        if c["disposition"] in ("trivial", "library") and len(c["note"]) < 8:
            errors.append("Callee %s marked %s with no note of what it does." % (c["address"], c["disposition"]))
    return errors


# ---------------------------------------------------------------- commands

def cmd_new(a):
    os.makedirs(a.run, exist_ok=True)
    commit = subprocess.run(["git", "-C", REPO, "rev-parse", a.paragon], check=True, capture_output=True, text=True).stdout.strip()
    snap = snapshot_paragon(a.run, commit)
    state = {"commit": commit, "snapshot": snap, "scope": a.scope.split(",") if a.scope else [],
             "roots": [hexaddr(x) for x in a.roots], "nodes": {}}
    for r in state["roots"]:
        state["nodes"][r] = {"status": "queued", "depth": 0, "parent": None, "attempts": 0}
    save(a.run, state)
    print("new run", a.run, "at", commit, "roots", state["roots"])


def in_scope(state, subs, addr):
    if not state["scope"]:
        return True
    return subs.get(addr) in state["scope"]


def work(run, addr, model, retries):
    g = ghidra()
    with LOCK:
        state = load(run)
        node = state["nodes"][addr]
        snap = state["snapshot"]
    if "facts" not in node:
        f = facts(g, addr)
        if f is None:
            with LOCK:
                state = load(run)
                state["nodes"][addr].update(status="failed", error="no function at this address in Ghidra")
                save(run, state)
            return addr, "failed"
        node["facts"] = f
        node["name"] = f["name"]
    retry_text, answer, errors = "", None, []
    for attempt in range(retries + 1):
        try:
            answer = ask(addr, node, snap, model, retry_text)
            errors = check(addr, node, answer, snap)
        except Exception as e:  # a crash is an error to retry, not a pass
            errors = ["The run failed: %s" % e]
        if not errors:
            break
        retry_text = "\nYOUR PREVIOUS ANSWER WAS INCOMPLETE. Fix all of these and answer again in full:\n- " + "\n- ".join(errors) + "\n"
    with LOCK:
        state = load(run)
        subs = ledger_subsystems(state["snapshot"])
        n = state["nodes"][addr]
        n.update(facts=node["facts"], name=node["name"], attempts=n.get("attempts", 0) + attempt + 1)
        if errors:
            n.update(status="failed", error=errors, answer=answer)
        else:
            n.update(status="done", answer=answer)
            nxt = []
            names = {c["address"].upper(): c["name"] for c in node["facts"]["callees"]}
            for c in answer["callees"]:
                ca = hexaddr(c["address"])
                if c["disposition"] == "descend" and not LIBRARY.match(names.get(ca.upper(), "")):
                    nxt.append(ca)
            for i in answer["indirect_calls"]:
                nxt.extend(hexaddr(t) for t in i["targets"] if re.match(r"0x[0-9a-fA-F]+$", t))
            for ca in nxt:
                if ca not in state["nodes"] and in_scope(state, subs, ca):
                    state["nodes"][ca] = {"status": "queued", "depth": n.get("depth", 0) + 1, "parent": addr, "attempts": 0}
                elif ca not in state["nodes"]:
                    state["nodes"][ca] = {"status": "out-of-scope", "depth": n.get("depth", 0) + 1, "parent": addr,
                                          "subsystem": subs.get(ca)}
        save(run, state)
    return addr, "failed" if errors else "done"


def cmd_run(a):
    done = 0
    with concurrent.futures.ThreadPoolExecutor(max_workers=a.workers) as pool:
        running = {}
        while True:
            with LOCK:
                state = load(a.run)
                queued = sorted((k for k, v in state["nodes"].items() if v["status"] == "queued" and k not in running),
                                key=lambda k: (state["nodes"][k]["depth"], k))
            while queued and len(running) < a.workers and (a.limit is None or done + len(running) < a.limit):
                k = queued.pop(0)
                with LOCK:
                    state = load(a.run)
                    state["nodes"][k]["status"] = "running"
                    save(a.run, state)
                running[k] = pool.submit(work, a.run, k, a.model, a.retries)
            if not running:
                break
            finished, _ = concurrent.futures.wait(running.values(), return_when=concurrent.futures.FIRST_COMPLETED)
            for k in [k for k, f in running.items() if f in finished]:
                f = running.pop(k)
                try:
                    addr, status = f.result()
                except Exception as e:
                    with LOCK:
                        state = load(a.run)
                        state["nodes"][k].update(status="failed", error=[str(e)])
                        save(a.run, state)
                    status = "failed"
                done += 1
                print(time.strftime("%H:%M:%S"), k, status, flush=True)
    cmd_status(a)


def cmd_status(a):
    state = load(a.run)
    counts = {}
    for v in state["nodes"].values():
        counts[v["status"]] = counts.get(v["status"], 0) + 1
    print(json.dumps(counts))


def cmd_report(a):
    state = load(a.run)
    rank = {"high": 0, "medium": 1, "low": 2}
    rows, missing, inferred, failed = [], [], [], []
    for k, v in sorted(state["nodes"].items()):
        ans = v.get("answer") or {}
        if v["status"] == "failed":
            failed.append((k, v.get("name"), v.get("error")))
        if v["status"] != "done":
            continue
        for d in ans.get("differences", []):
            rows.append((rank.get(d["impact"], 3), k, v.get("name"), d))
        if ans.get("verdict") == "missing":
            missing.append((k, v.get("name"), ans.get("summary", "")))
        for i in ans.get("inferred", []):
            inferred.append((k, v.get("name"), i))
    rows.sort(key=lambda r: (r[0], r[1]))
    counts = {}
    for v in state["nodes"].values():
        counts[v["status"]] = counts.get(v["status"], 0) + 1
    out = ["# chain report: roots %s, Paragon %s" % (", ".join(state["roots"]), state["commit"][:10]), "",
           "Coverage: " + ", ".join("%s %d" % kv for kv in sorted(counts.items())), "",
           "## Differences (%d)" % len(rows), "", "| impact | function | what | vanilla | Paragon | fix |", "|---|---|---|---|---|---|"]
    for _, k, name, d in rows:
        out.append("| %s | %s %s | %s | %s | %s | %s |" % (d["impact"], k, name, d["what"], d["vanilla"], d["paragon"], d["fix"]))
    out += ["", "## Missing in Paragon (%d)" % len(missing), ""] + ["- %s %s: %s" % m for m in missing]
    out += ["", "## Inferred (%d)" % len(inferred), ""] + ["- %s %s: %s (tried: %s)" % (k, n, i["what"], i["tried"]) for k, n, i in inferred]
    out += ["", "## Failed (%d)" % len(failed), ""] + ["- %s %s: %s" % f for f in failed]
    path = os.path.join(a.run, "report.md")
    with open(path, "w", encoding="utf-8") as f:
        f.write("\n".join(out) + "\n")
    print(path, len(rows), "differences")


def main():
    ap = argparse.ArgumentParser()
    sp = ap.add_subparsers(dest="cmd", required=True)
    n = sp.add_parser("new"); n.add_argument("run"); n.add_argument("roots", nargs="+")
    n.add_argument("--scope", default=""); n.add_argument("--paragon", default="origin/master")
    r = sp.add_parser("run"); r.add_argument("run"); r.add_argument("--workers", type=int, default=3)
    r.add_argument("--model", default="sonnet"); r.add_argument("--limit", type=int); r.add_argument("--retries", type=int, default=3)
    s = sp.add_parser("status"); s.add_argument("run")
    p = sp.add_parser("report"); p.add_argument("run")
    a = ap.parse_args()
    {"new": cmd_new, "run": cmd_run, "status": cmd_status, "report": cmd_report}[a.cmd](a)


if __name__ == "__main__":
    main()
