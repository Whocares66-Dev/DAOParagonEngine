"""chain.py: a deterministic orchestrator that walks the exe's call graph and makes agents audit it one function at a
time, against Paragon's code, until nothing is left.

The script decides everything an agent would cut short: what exists (Ghidra's callees, callers, branches, indirect
sites), which callees are plumbing (by name) or trivial (by size), what an indirect call reaches (it reads the vtable
slots the agent names), what Paragon code may do the work (it greps the snapshot), whether an answer is complete, and
what an inference waits for (it queues the function and asks again with its audit attached). The agent only reads one
function and fills a fixed JSON answer (schema.json). With --readings auto one reading is taken and the script
decides whether a second blind one is (it is when the function is over the opus threshold, has an indirect call site,
was read as equivalent or not-needed, or lies under a --critical root; never for a small straight-line one); two
readings are diffed, each reader is sent the other's disagreements once, and a node whose readings stay apart fails. State lives in <run>/state.json,
so a stopped run resumes.

    python chain.py new    <run> <addr> [<addr>...] [--purpose port|triage] [--readings auto|1|2] [--critical <addr>,...]
                                 [--stop Rendering,...] [--paragon <commit>]
    python chain.py run    <run> [--workers 3] [--limit N] [--retries 3] [--readings auto|1|2] [--model sonnet]
                                 [--big-model opus] [--opus-over 150] [--max-turns 80]
    python chain.py status <run>
    python chain.py report <run>            # <run>/report.md
    python chain.py spec   <run> [--root-order]  # <run>/spec/<addr>.md, the porter's brief per function
    python chain.py fields <run>            # <run>/fields.md, every field by (object, offset): names, readers, writers
    python chain.py ledger <run>            # <run>/audited.csv, each function's audit for tools/coverage.py
    python chain.py verify <run> <patch> [--note <file>] [--tree <worktree>] [--no-tests]
    python chain.py diffaudit <run> <audit.md>   # <run>/diffaudit-<name>.md: the run's differences against a hand audit's
    python chain.py rerun  <run> --paragon <commit> [--out <run2>] [run's options]

Paragon is read from a read-only snapshot (git archive) of crates/, native/ and the ledger at a commit, with DAOLib's
src/dao/core at DAOLib's pushed master (refs/remotes/origin/master; DAOLIB_REV overrides) under daolib/. The exe's facts are cached by address and answers by (address,
Paragon commit, DAOLib commit) outside any run (ghidra_mcp.CACHE), so a function shared by chains is read once.
"""
import argparse
import concurrent.futures
import copy
import csv
import hashlib
import io
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
from ghidra_mcp import CACHE, Exe, _cached  # noqa: E402
import rules  # noqa: E402
import extras  # noqa: E402
import pipeline  # noqa: E402
import portfiles  # noqa: E402

# The repository is two folders up (tools/chain/); the siblings sit beside it, as CLAUDE.md lays them out.
REPO = os.environ.get("PARAGON_REPO") or os.path.dirname(os.path.dirname(HERE))
SIBLINGS = os.path.dirname(REPO)
DAOLIB = os.environ.get("DAOLIB_DIR") or os.path.join(SIBLINGS, "DAOLib")
DAOLIB_DEV = os.path.join(DAOLIB, "dev")
ADDRLIB = os.path.join(os.environ.get("ADDRLIB_DIR") or os.path.join(SIBLINGS, "DAOAddressLibrary"), "tools", "addrlib.py")
ELGARA = os.environ.get("ELGARA_DIR") or os.path.join(SIBLINGS, "DAOElgaraShaders")
SCHEMA = os.path.join(HERE, "schema.json")
MCP = os.path.join(HERE, "ghidra-only.mcp.json")
LOCK = threading.Lock()
BUDGET = extras.Budget()  # every dollar a call costs, as it is paid; cmd_run gives it the cap

# Plumbing never worth an agent: the script marks these library by name, before the prompt.
LIBRARY = re.compile(r"^(operator_|_|std::|ECString::|ECBase::|SmartData::|General::SafePointer|Stub::|CDataArrays::(Get|Set)|"
                     r"Core::Vector|Clock::|memset|memcpy|memmove|strlen|wcs|__)")
# Trivial by size: at most this many instructions, no conditional branch, no indirect call, no call outside LIBRARY.
TRIVIAL_INSTRUCTIONS = 12
# Subsystems (dev/exe_ledger.csv) a chain does not descend into; everything else is followed, `unknown` and no row too.
DEFAULT_STOP = "Rendering,Online,Network,Video,Tools,Compiler"
TERMINAL = ("done", "failed", "stopped")
MAX_REASKS = 2  # how many times a node may wait for the functions its inferences name
CODE_CUT = 60000
# --readings auto: a function the script judges small and straight-line is never read twice.
SMALL_INSTRUCTIONS = 40

LAZY = re.compile(r"\b(did ?n[o']t|not (read|descend|dump|decompil|follow|check|look|open|resolv)\w*|was not (read|examined)|"
                  r"no time|out of scope|beyond (the )?scope|for brevity|skipp(ed|ing))\b", re.I)
NOFIX = re.compile(r"\b(no (fix|change|port)s? (is |are )?(needed|required)|nothing to (fix|port|change)|none needed|no action|"
                   r"structural(ly)? only|purely structural|not observable|no observable|unobservable|cosmetic|same (observable )?behaviou?r|"
                   r"behaviou?r(ally)? (is )?(the same|identical|equivalent))\b", re.I)
NO_CALLER = re.compile(r"\b(no callers?|never called|nothing (calls|reads)|dead code|unused|unreachable)\b", re.I)
ADDR8 = re.compile(r"0x[0-9A-Fa-f]{8}\b")


def hexaddr(a):
    return "0x%08X" % int(str(a).strip(), 16)


def is_addr(s):
    return bool(re.fullmatch(r"\s*0x[0-9A-Fa-f]{8}\s*", s or ""))


def hexint(s):
    m = re.search(r"0x([0-9A-Fa-f]+)|(\d+)", s or "")
    if not m:
        return None
    return int(m.group(1), 16) if m.group(1) else int(m.group(2))


_EXE = threading.local()


def exe():
    if not hasattr(_EXE, "x"):
        _EXE.x = Exe()
    return _EXE.x


def disposition(c):
    """library, trivial or audit: the script's decision for a callee, from its name and its size."""
    if c.get("external") or LIBRARY.match(c["name"]):
        return "library"
    outside = [n for n in c.get("calls", []) if not LIBRARY.match(n)]
    if c["instructions"] <= TRIVIAL_INSTRUCTIONS and not c["conditional"] and not c["indirect"] and not outside:
        return "trivial"
    return "audit"


def slot_hint(site):
    """The vtable slot an indirect call reads, from its instruction or the MOV that loaded its register."""
    m = re.search(r"\[(E\w\w)(?: \+ (0x[0-9a-fA-F]+))?\]", site["ins"])
    if m and site["ins"].split()[0] in ("CALL", "JMP"):
        return int(m.group(2) or "0", 16), m.group(1)
    m = re.match(r"(?:CALL|JMP) (E\w\w)$", site["ins"])
    if not m:
        return None, None
    reg = m.group(1)
    for p in site.get("prev", []):
        if re.match(r"\w+ %s," % reg, p):
            m2 = re.match(r"MOV %s,dword ptr \[(E\w\w)(?: \+ (0x[0-9a-fA-F]+))?\]" % reg, p)
            return (int(m2.group(2) or "0", 16), m2.group(1)) if m2 else (None, None)
    return None, None


def needed_sites(facts):
    """Indirect sites the agent must resolve: not those Ghidra already resolves to functions or imports."""
    out = []
    for s in facts["indirect"]:
        known = s.get("known") or []
        if known and all(k[0] in ("function", "external") for k in known):
            continue
        out.append(s)
    return out


def script_targets(facts):
    return {s["site"]: sorted({k[1] for k in s.get("known") or [] if k[0] == "function"}) for s in facts["indirect"]
            if s.get("known") and all(k[0] in ("function", "external") for k in s["known"])}


def in_body(facts, a):
    v = int(a, 16)
    return any(int(lo, 16) <= v <= int(hi, 16) for lo, hi in facts["ranges"])


# ---------------------------------------------------------------- state, snapshot, ledger

def load(run):
    with open(os.path.join(run, "state.json"), encoding="utf-8") as f:
        return json.load(f)


def save(run, state):
    path = os.path.join(run, "state.json")
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(state, f, indent=1)
    for attempt in range(50):  # Windows refuses the replace while a reader (a watch, a report) has the file open
        try:
            os.replace(tmp, path)
            return
        except PermissionError:
            time.sleep(0.2)
    os.replace(tmp, path)


def git(*args, cwd=REPO):
    return subprocess.run(["git", "-C", cwd, *args], check=True, capture_output=True).stdout


def snapshot(run, commit, daolib_commit):
    dest = os.path.join(run, "paragon")
    if os.path.isdir(dest):
        return dest
    data = git("archive", "--format=tar", commit, "crates", "native", "dev/exe_ledger.csv", "dev/ledger_notes.csv")
    with tarfile.open(fileobj=io.BytesIO(data)) as t:
        t.extractall(dest)
    if daolib_commit:
        data = git("archive", "--format=tar", "--prefix=daolib/", daolib_commit, "src/dao/core", cwd=DAOLIB)
        with tarfile.open(fileobj=io.BytesIO(data)) as t:
            t.extractall(dest)
    return dest


_LEDGERS, _SOURCES, _CACHE_LOCK = {}, {}, threading.Lock()


def ledger(snap):
    """gog -> the ledger's row with its note (dev/exe_ledger.csv and dev/ledger_notes.csv of the snapshot), read once."""
    with _CACHE_LOCK:
        if snap not in _LEDGERS:
            out = {}
            path = os.path.join(snap, "dev", "exe_ledger.csv")
            if os.path.exists(path):
                with open(path, encoding="utf-8") as f:
                    for r in csv.DictReader(f):
                        out[hexaddr(r["gog"])] = dict(r)
            path = os.path.join(snap, "dev", "ledger_notes.csv")
            if os.path.exists(path):
                with open(path, encoding="utf-8") as f:
                    for r in csv.DictReader(f):
                        out.setdefault(hexaddr(r["gog"]), {}).update(decision=r["decision"], decision_note=r["note"])
            _LEDGERS[snap] = out
        return _LEDGERS[snap]


def priors():
    """gog -> the systematic reading's (#351) reconciled final for the function: the finals' rows by ID, the address library's
    gog-1.05 column giving the address."""
    return extras.load_priors(os.path.join(os.path.dirname(os.path.dirname(ADDRLIB)), "data", "addresses.csv"))


def sources(snap):
    """The snapshot's code files (.rs, .cpp, .h), as (path relative to the snapshot, lines), read once."""
    with _CACHE_LOCK:
        if snap not in _SOURCES:
            out = []
            for root, _, files in os.walk(snap):
                for fn in files:
                    if fn.endswith((".rs", ".cpp", ".h", ".hpp")):
                        p = os.path.join(root, fn)
                        with open(p, encoding="utf-8", errors="replace") as f:
                            out.append((os.path.relpath(p, snap).replace(os.sep, "/"), f.read().splitlines()))
            _SOURCES[snap] = out
        return _SOURCES[snap]


def candidates(snap, addr, name, limit=40):
    """Where the snapshot cites the function: its address in either form, then its name."""
    by_addr = re.compile(r"0x0*%x\b" % int(addr, 16), re.I)
    names = [name] if name else []
    method = (name or "").split("::")[-1]
    if len(method) >= 10 and method != name:
        names.append(method)
    by_name = re.compile("|".join(r"\b%s\b" % re.escape(n) for n in names)) if names else None
    hits, seen = [], set()
    for pat in [by_addr] + ([by_name] if by_name else []):
        for path, lines in sources(snap):
            for i, line in enumerate(lines, 1):
                if (path, i) not in seen and pat.search(line):
                    seen.add((path, i))
                    hits.append("%s:%d: %s" % (path, i, line.strip()[:160]))
                    if len(hits) >= limit:
                        return hits
    return hits


CALLEE_CUT, CALLEES_CUT, AROUND, AROUND_CUT = 12000, 60000, 20, 30000


def callee_code(facts):
    """The audited callees' decompiles (from the facts cache, which the callee's own audit reuses), each and all cut."""
    out, total = [], 0
    for c in facts["callees"]:
        if disposition(c) != "audit" or total >= CALLEES_CUT:
            continue
        f = exe().facts(c["address"]) or {}
        code = (f.get("decompile") or "")[:CALLEE_CUT]
        if code:
            out.append("### %s %s%s\n%s" % (c["address"], c["name"], " (cut)" if len(f.get("decompile") or "") > CALLEE_CUT
                                                                         else "", code))
            total += len(code)
    return "\n\n".join(out) or "(none)"


def around(snap, hits):
    """The snapshot's lines around each citation the grep found, so the Paragon side is read, not searched for."""
    files = dict(sources(snap))
    out, total = [], 0
    for h in hits:
        path, line = h.split(":", 2)[:2]
        lines = files.get(path)
        if not lines or total >= AROUND_CUT:
            continue
        i = int(line)
        lo, hi = max(1, i - AROUND), min(len(lines), i + AROUND)
        block = "\n".join("%d: %s" % (n, lines[n - 1]) for n in range(lo, hi + 1))
        out.append("### %s:%d-%d\n%s" % (path, lo, hi, block))
        total += len(block)
    return "\n\n".join(out) or "(none)"


def is_code_line(line):
    s = line.strip()
    return bool(s) and not s.startswith(("//", "/*", "*", "#[doc"))


# ---------------------------------------------------------------- the agent

# The fixed instructions go in the system prompt, byte-identical across every call of a run (the snapshot path is the
# run's), so the prompt cache reads them instead of writing them per call; only the function's facts are the message.
SYSTEM = """You audit ONE function of Dragon Age: Origins' exe (DAOrigins.exe, GOG 1.05) against Paragon, its Rust port.
You are one of several independent readers of the function named in the message; your answer is diffed against the
others', branch by branch, field by field, target by target and verdict, whatever the verdict ("equivalent" is read
by every reader too).

1. Read it whole: its decompile and disassembly are below. Trust the disassembly where they disagree (wrong calling
   conventions, swapped parameters, and unnamed offset_0xN fields 4 bytes short have all fooled readers before). Use
   ghidra-dao (get_code, get_data_at, xrefs; get_task_status fetches an async result) for callees' bodies and vtables.
   Read only; never rename or change anything in Ghidra.
2. Branches: answer EVERY conditional jump and switch listed below, by its address, with the comparison under which
   the jump is taken, its operands in the schema's forms, and its effect.
3. Fields: every field read or written, by the class (never "this") and the real byte offset.
4. Callees: answer every callee listed under "audited" and "trivial": when it is reached (cite the branch) and what the
   call does here. The script has already decided which are audited on their own; do not judge that.
5. Indirect sites: for each, give every vtable the object can have there (its address, a Class::vftable label; derived
   classes too) and the slot's byte offset: the script reads the slot and checks it is a function. A stored function
   pointer goes in targets. Only if no vtable or pointer can be found, say in unresolved which you looked for (address).
6. Paragon: find where Paragon (crates/core is the rules, crates/paragon/src the app, native/ the shim) or DAOLib's core
   (daolib/src/dao/core, which Paragon calls through the shim) does this function's work, in the snapshot at {snap}.
   Cite code lines (.rs, .cpp, .h), not comments. The script's grep of the snapshot is below; start there.
7. Verdict, judged by what a player or a state diff of the two games would see:
   - equivalent: every observable the same; the structure may differ (an idiomatic port is expected to);
   - different: a condition, value, order of effects or timing that would be seen differs;
   - missing: Paragon does not do it;  not-needed: nothing observable depends on it;
   - daolib: the work belongs in DAOLib core; give core's file:line, or what core lacks, in daolib_handoff;
   - shader: the work is a draw call whose shader decides it; name the shader family and pass in shader_handoff (the
     shader is judged against its decompiled listing elsewhere: do not decompile shaders). Any draw call this
     function makes names its family and pass in shader_handoff, whatever the verdict.
   A difference names its observable and the instruction in this function (vanilla_address). A structural difference
   with no observable is not a difference: leave it out.
8. inferred only for what the exe truly cannot tell you. Name the function, vtable or data it hinges on by address:
   the script will audit a function first and ask you again with its audit, or attach the data. "Did not read" is not
   an inference; read it.

DAOLib's notes ({daolib}) may help but have been wrong; the exe is the authority. Look names up with
`python {addrlib} lookup <addr|name>` if you need them.

Answer with the JSON object only."""

PROMPT = """Function: {addr} {name}, {instructions} instructions, {ncallers} callers; {readings} readers.

The ledger's row for this function (dev/exe_ledger.csv, dev/ledger_notes.csv): {ledger}

The prior reading: {prior}

Called from (Ghidra's callers): {callers}
Reached in this chain from: {via}

The snapshot's lines citing this function (by address, then by name):
{candidates}

Conditional jumps and switches (answer each by address):
{branches}

Callees, audited on their own (answer each):
{audited}

Callees, trivial (whole listing given; answer each):
{trivial}

Callees, library plumbing (not asked): {library}

Indirect sites (resolve each):
{indirect}
{context}
The audited callees' decompiles (the script fetched them; use get_code only for what is cut or not here):
{callee_code}

The snapshot's code around each citation above (Read or Grep only for what is not here):
{around}

Decompile{dcut}:
{decompile}

Disassembly{acut}:
{disassembly}
{retry}
Answer with the JSON object only."""


def digest(node):
    """A finished node as context for another's prompt."""
    a = node.get("answer") or {}
    if node["status"] != "done":
        return {"name": node.get("name"), "status": node["status"], "error": node.get("error")}
    return {"name": node.get("name"), "verdict": a.get("verdict"), "summary": a.get("summary"),
            "branches": [{"address": b["address"], "condition": b["condition"], "effect": b["effect"]}
                         for b in a.get("branches", [])],
            "indirect": node.get("targets")}


def build_prompt(addr, facts, info, retry_text):
    cut = lambda s: s[:CODE_CUT]  # noqa: E731
    note = lambda s: " (cut at %d of %d characters: read the rest with get_code)" % (CODE_CUT, len(s)) if len(s) > CODE_CUT else ""  # noqa: E731
    by = {"audit": [], "trivial": [], "library": []}
    for c in facts["callees"]:
        by[disposition(c)].append(c)
    audited = "\n".join("- %s %s (%d instructions, %d conditional, %d indirect, calls %s)"
                        % (c["address"], c["name"], c["instructions"], c["conditional"], c["indirect"],
                           ", ".join(c["calls"][:8]) or "nothing") for c in by["audit"]) or "(none)"
    trivial = "\n".join("- %s %s:\n    %s" % (c["address"], c["name"], "\n    ".join(c["listing"])) for c in by["trivial"]) or "(none)"
    library = ", ".join("%s %s" % (c["address"], c["name"]) for c in by["library"]) or "(none)"
    indirect = []
    for s in needed_sites(facts):
        slot, base = slot_hint(s)
        hint = " reads slot 0x%X of the vtable at [%s]" % (slot, base) if slot is not None else ""
        indirect.append("- %s %s (%s)%s; before it: %s" % (s["site"], s["ins"], s["kind"], hint, " / ".join(s["prev"][:4])))
    vt = info.get("vtables")
    if vt:
        indirect.append("  The function's own class's vtables: " + ", ".join("%s %s" % (n, a) for n, a in vt))
    branches = "\n".join("- %s %s (%s)" % (b["address"], b["ins"], b["kind"]) for b in facts["branches"]) or "(none)"
    context = ""
    if info.get("context"):
        context = ("\nThe functions your earlier reading inferred about have now been audited; their audits are here. "
                   "Replace each inference with what they show:\n" + json.dumps(info["context"], indent=1)[:40000] + "\n")
    context += info.get("sweep_context") or ""
    system = SYSTEM.format(snap=info["snap"], daolib=DAOLIB_DEV, addrlib=ADDRLIB)
    return system, PROMPT.format(
        readings=info["readings"], addr=addr, name=facts["name"], instructions=facts["instructions"],
        ncallers=len(facts["callers"]), snap=info["snap"], prior=extras.prior_text(info.get("prior")), ledger=json.dumps(info["ledger"]) if info["ledger"] else "(no row)",
        callers=", ".join("%s %s" % (c["address"], c["name"]) for c in facts["callers"][:30]) or "(none in Ghidra)",
        via="; ".join("%s %s when %s" % (v["parent"], v.get("parent_name") or "", v.get("when") or "?") for v in info["via"]) or "(a root)",
        candidates="\n".join(info["candidates"]) or "(no line cites it)",
        callee_code=callee_code(facts), around=around(info["snap"], info["candidates"]),
        branches=branches, audited=audited, trivial=trivial, library=library, indirect="\n".join(indirect) or "(none)",
        context=context, dcut=note(facts["decompile"]), acut=note(facts["disassembly"]),
        decompile=cut(facts["decompile"]), disassembly=cut(facts["disassembly"]), retry=retry_text)


EXE_TOOLS = ["mcp__ghidra-dao__get_code", "mcp__ghidra-dao__get_task_status", "mcp__ghidra-dao__xrefs",
             "mcp__ghidra-dao__get_data_at", "mcp__ghidra-dao__get_function_signature",
             "mcp__ghidra-dao__search_functions_by_name", "Read", "Grep", "Glob"]


class AskError(RuntimeError):
    """A call that failed after it may have been paid for: `cost` is what claude reported, counted already."""

    def __init__(self, msg, cost=0.0):
        super().__init__(msg)
        self.cost = cost


class LimitHit(RuntimeError):
    """Claude Code refused the call for a usage limit (the 5-hour or weekly cap, HTTP 429). Not the function's fault: the
    run stops launching, puts the node back in the queue and exits; nothing is marked failed (on 2026-11-07 a weekly cap
    failed about 1,680 readings in a burst while the driver kept launching)."""


LIMIT = re.compile(r"hit your (?:5-hour |weekly |usage |daily )?limit|rate_limit|HTTP 429|usage limit reached", re.I)
STOP = threading.Event()  # set by the first LimitHit: no worker starts another call


def ask(prompt, snap, model, max_turns, addr=None, schema=None, tools=None):
    system, prompt = prompt
    tools = EXE_TOOLS + ["Bash(python " + ADDRLIB.replace("\\", "/") + ":*)"] if tools is None else tools
    cmd = ["claude", "-p", "--output-format", "json", "--model", model, "--max-turns", str(max_turns),
           "--append-system-prompt", system,
           "--json-schema", schema or open(SCHEMA, encoding="utf-8").read(),
           "--mcp-config", MCP, "--strict-mcp-config",
           "--allowedTools", *tools,
           "--add-dir", snap, DAOLIB_DEV]
    home = os.path.join(CACHE, "agent-cwd")  # empty: no project instructions, memory or git status in the prompt
    os.makedirs(home, exist_ok=True)
    if STOP.is_set():
        raise LimitHit("a usage limit was hit; no new calls")
    p = subprocess.run(cmd, input=prompt, capture_output=True, text=True, encoding="utf-8", timeout=3600, cwd=home)
    paid = extras.cost_from_output(p.stdout)  # a call that fails (max turns, a bad answer) is still billed
    BUDGET.add(addr, paid)
    if p.returncode != 0 and LIMIT.search((p.stderr or "") + (p.stdout or "")):
        STOP.set()
        raise LimitHit((p.stderr or p.stdout)[-400:])
    if p.returncode != 0:
        raise AskError("claude exit %d: %s" % (p.returncode, (p.stderr or p.stdout)[-2000:]), paid)
    try:
        out = json.loads(p.stdout)
        result = out.get("structured_output") or out.get("result")
        if isinstance(result, str):
            result = json.loads(result)
    except ValueError as e:
        raise AskError("claude's answer is not JSON: %s" % e, paid)
    with open(os.path.join(CACHE, "usage.jsonl"), "a", encoding="utf-8") as f:  # where the money goes, per call
        f.write(json.dumps({"t": time.time(), "addr": addr, "model": model, "prompt_chars": len(prompt), "system_chars": len(system), "turns": out.get("num_turns"),
                            "usage": out.get("usage"), "cost": out.get("total_cost_usd")}) + chr(10))
    return result, float(out.get("total_cost_usd") or 0)


# ---------------------------------------------------------------- the mechanical check

def check(addr, facts, answer, info, dumped):
    """The answer's errors, and what the script derives from it: indirect targets, unresolved sites, inference waits."""
    errors, derived = [], {"targets": script_targets(facts), "unresolved": [], "waits": []}
    snap = info["snap"]
    if not is_addr(answer.get("address", "")) or hexaddr(answer["address"]) != addr:
        errors.append("The answer's address must be %s." % addr)
    # Branches: every conditional jump and switch, by address, and nothing else.
    need = {b["address"] for b in facts["branches"]}
    got = {}
    for b in answer.get("branches", []):
        if not is_addr(b["address"]):
            errors.append("Branch '%s': its address must be the jump's, 0x%%08X." % b["condition"][:60])
            continue
        got[hexaddr(b["address"])] = b
    dis_lines = rules.parse_dis(facts.get("disassembly"))
    for k, b in got.items():
        errors += rules.literal_errors(dict(b, address=k), dis_lines)
    if need - set(got):
        errors.append("These conditional jumps or switches are not answered: " + ", ".join(sorted(need - set(got))))
    if set(got) - need:
        errors.append("These are not conditional jumps of this function: " + ", ".join(sorted(set(got) - need)))
    for f in answer.get("fields", []):
        if hexint(f["offset"]) is None:
            errors.append("Field '%s': its offset '%s' is not a number." % (f["name"][:40], f["offset"]))
        if f["object"].strip().lower() in ("this", "self", "*this"):
            errors.append("Field '%s': name the class, not 'this'." % f["name"][:40])
    # Callees: every audited and trivial one, and no invented ones.
    names = {c["address"]: c for c in facts["callees"]}
    need = {a for a, c in names.items() if disposition(c) != "library"}
    got = set()
    for c in answer.get("callees", []):
        if not is_addr(c["address"]) or hexaddr(c["address"]) not in names:
            errors.append("Callee %s is not a direct callee of this function in Ghidra; answer only the listed ones." % c["address"])
            continue
        got.add(hexaddr(c["address"]))
        if len(c.get("reached_when", "").strip()) < 5:
            errors.append("Callee %s: say when it is reached ('always', or the branch)." % c["address"])
    if need - got:
        errors.append("These callees are not answered: " + ", ".join(sorted(need - got)))
    # Indirect sites: resolved by the script from the vtables and slots the agent names.
    sites = {s["site"]: s for s in needed_sites(facts)}
    answered = {}
    for i in answer.get("indirect_calls", []):
        if is_addr(i["site"]) and hexaddr(i["site"]) in sites:
            answered[hexaddr(i["site"])] = i
        else:
            errors.append("Indirect site %s is not one of the listed sites." % i["site"])
    if set(sites) - set(answered):
        errors.append("These indirect sites are not answered: " + ", ".join(sorted(set(sites) - set(answered))))
    pairs = []
    for site, i in answered.items():
        hint, _ = slot_hint(sites[site])
        for r in i["resolutions"]:
            slot = hexint(r["slot"])
            if not is_addr(r["vtable"]) or slot is None:
                errors.append("Site %s: a resolution needs the vtable's address (0x%%08X) and the slot's offset." % site)
                continue
            if hint is not None and slot != hint:
                errors.append("Site %s reads slot 0x%X (%s); you gave 0x%X." % (site, hint, sites[site]["prev"][:1], slot))
                continue
            pairs.append((site, hexaddr(r["vtable"]), slot))
        for t in i["targets"]:
            if not is_addr(t):
                errors.append("Site %s: target '%s' is not an address; give functions as 0x%%08X." % (site, t[:60]))
    slots = exe().slots([(v, s) for _, v, s in pairs]) if pairs else {}
    funcs = exe().funcs([hexaddr(t) for i in answered.values() for t in i["targets"] if is_addr(t)])
    for site, i in answered.items():
        tg = set()
        for s2, v, s in pairs:
            if s2 != site:
                continue
            r = slots[(v, s)]
            if r.get("function"):
                tg.add(r["function"])
            else:
                errors.append("Site %s: slot 0x%X of %s (label '%s') holds %s, which is not a function: that is not a "
                              "vtable of the object here." % (site, s, v, r.get("label"), r.get("pointer")))
        for t in i["targets"]:
            if is_addr(t):
                if funcs[hexaddr(t)].get("function"):
                    tg.add(hexaddr(t))
                else:
                    errors.append("Site %s: %s is not a function's entry in Ghidra." % (site, hexaddr(t)))
        if tg:
            derived["targets"][site] = sorted(tg)
        elif not i["resolutions"] and not i["targets"]:
            u = i.get("unresolved", "")
            if len(u) < 30 or not ADDR8.search(u) or LAZY.search(u):
                errors.append("Site %s is unresolved: name the vtable or pointer you looked for by address, and what it "
                              "held; better, give the vtable and slot." % site)
            else:
                derived["unresolved"].append({"site": site, "looked_for": u})
    # Paragon's lines: code in the snapshot.
    for p in answer.get("paragon", []):
        if not p["file"].endswith((".rs", ".cpp", ".h", ".hpp")):
            errors.append("Paragon citation %s is not code (.rs, .cpp, .h)." % p["file"])
            continue
        path = os.path.join(snap, p["file"].replace("/", os.sep))
        if not os.path.isfile(path):
            errors.append("Paragon file %s does not exist in the snapshot." % p["file"])
            continue
        with open(path, encoding="utf-8", errors="replace") as f:
            lines = f.read().splitlines()
        if not 1 <= p["line"] <= len(lines):
            errors.append("%s has %d lines; line %d does not exist." % (p["file"], len(lines), p["line"]))
        elif not is_code_line(lines[p["line"] - 1]):
            errors.append("%s:%d is a comment or blank; cite the code that does the work." % (p["file"], p["line"]))
    if re.search(r"not audited|could not be read|couldn.t read|unable to (read|decompile)", answer.get("summary", ""), re.I):
        errors.append("The summary says the function was not read. Read it: the decompile and disassembly are in the prompt.")
    # The verdict.
    v, diffs = answer.get("verdict"), answer.get("differences", [])
    if v == "different" and not diffs:
        errors.append("Verdict 'different' with no differences listed.")
    if v in ("equivalent", "not-needed") and diffs:
        errors.append("Verdict '%s' but differences are listed: if an observable differs, the verdict is 'different'." % v)
    if v in ("equivalent", "different") and not answer.get("paragon"):
        errors.append("Verdict '%s' needs the code line that does the work." % v)
    if v == "daolib":
        h = answer.get("daolib_handoff") or {}
        m = re.match(r"(daolib/.+):(\d+)$", h.get("core", "").strip())
        if m:
            path = os.path.join(snap, m.group(1).replace("/", os.sep))
            if not os.path.isfile(path):
                errors.append("daolib_handoff.core %s does not exist in the snapshot." % m.group(1))
        elif len(h.get("lacks", "")) < 20:
            errors.append("Verdict 'daolib' needs daolib_handoff: core's daolib/src/dao/core/...:LINE, or what core lacks.")
    if v == "shader":
        h = answer.get("shader_handoff") or {}
        if len(h.get("family", "").strip()) < 3 or not h.get("pass", "").strip():
            errors.append("Verdict 'shader' needs shader_handoff: the shader family (as shaders.erf names it) and the pass.")
    ncallers = len(facts["callers"])
    text = " ".join([answer.get("summary", "")] + [d.get("what", "") for d in diffs])
    if v == "not-needed" and NO_CALLER.search(text) and ncallers:
        errors.append("'Not needed, no caller' but Ghidra lists %d callers: %s." % (
            ncallers, ", ".join(c["address"] + " " + c["name"] for c in facts["callers"][:10])))
    if v == "not-needed" and not answer.get("paragon") and ncallers and (info["ledger"] or {}).get("state") != "not-needed":
        errors.append("Verdict 'not-needed' for a function with %d callers needs the Paragon code that makes it so." % ncallers)
    for d in diffs:
        if not is_addr(d["vanilla_address"]) or not in_body(facts, d["vanilla_address"]):
            errors.append("Difference '%s': vanilla_address %s is not an instruction of this function." % (d["what"][:60], d["vanilla_address"]))
        if len(d["observable"].strip()) < 15:
            errors.append("Difference '%s': say what a player or a state diff would see." % d["what"][:60])
        if any(NOFIX.search(d[k]) for k in ("what", "observable", "fix")):
            errors.append("Difference '%s' says nothing observable differs or no fix is needed: then it is not a difference; "
                          "drop it." % d["what"][:60])
        if v == "different" and not re.search(r"\.(rs|cpp|h)(:\d+)?", d["paragon"]) and not re.search(r"\b(absent|missing|nothing)\b", d["paragon"], re.I):
            errors.append("Difference '%s': its Paragon side cites no file:line." % d["what"][:60])
    # Inferences: no admissions of not reading; an address named becomes a wait or an attachment.
    context = set(info.get("context") or {})
    for i in answer.get("inferred", []):
        if len(i.get("tried", "")) < 20 or LAZY.search(i["tried"]) or LAZY.search(i["what"]):
            errors.append("Inferred '%s': not reading is not an inference; read it (the tools are there)." % i["what"][:60])
            continue
        addrs = [hexaddr(i["address"])] if is_addr(i.get("address", "")) else []
        addrs += [hexaddr(a) for a in ADDR8.findall(i["what"]) if hexaddr(a) not in addrs]
        known = exe().funcs([a for a in addrs if a != addr]) if addrs else {}
        for a, f in known.items():
            if a in context:
                errors.append("Inferred '%s' names %s, whose audit is attached above: use it." % (i["what"][:60], a))
            elif f.get("function"):
                d = disposition(f)
                if d == "trivial" and a in names:
                    errors.append("Inferred '%s' names %s, a trivial callee whose whole listing is in the prompt." % (i["what"][:60], a))
                elif d == "audit":
                    derived["waits"].append(f["address"] or a)
            elif a not in dumped:
                dumped.add(a)
                dump = exe().dump(a)
                errors.append("Inferred '%s' names %s; here is what is stored there (label '%s'), read it: %s" % (
                    i["what"][:60], a, dump["label"], json.dumps(dump["rows"])))
    return errors, derived


# ---------------------------------------------------------------- two readings, diffed

def union_targets(d1, d2):
    return {k: sorted(set(d1.get(k, [])) | set(d2.get(k, []))) for k in set(d1) | set(d2)}


def merge(a, b, facts):
    """Reading A, with the differences and inferences reading B adds (by basic block and by text)."""
    out = json.loads(json.dumps(a))
    have = {block_of(facts, d["vanilla_address"]) for d in out["differences"]}
    out["differences"] += [d for d in b["differences"] if block_of(facts, d["vanilla_address"]) not in have]
    if (b.get("prior") or {}).get("verdict") == "disagree" and (out.get("prior") or {}).get("verdict") != "disagree":
        out["prior"] = b["prior"]
    have = {i["what"] for i in out["inferred"]}
    out["inferred"] += [i for i in b["inferred"] if i["what"] not in have]
    return out


# ---------------------------------------------------------------- one node

def under_critical(nodes, k, critical):
    """The play-critical root k's ancestry reaches, or None: a node is under a root when it is one, or a parent is."""
    seen, todo = set(), [k]
    while todo:
        x = todo.pop()
        if x in seen or x not in nodes:
            continue
        seen.add(x)
        if x in critical:
            return x
        todo += [v["parent"] for v in nodes[x].get("via") or []]
    return None


def double_reasons(facts, first, nodes, addr, critical, opus_over):
    """Why a second blind reading is taken under --readings auto (empty: it is not), from the facts and the first
    reading's verdict. A small straight-line function (no conditional branch, no indirect site) never gets one."""
    if facts["instructions"] <= SMALL_INSTRUCTIONS and not facts["branches"] and not facts["indirect"]:
        return []
    why = []
    if facts["instructions"] > opus_over:
        why.append("%d instructions, over %d" % (facts["instructions"], opus_over))
    if facts["indirect"]:
        why.append("%d indirect call site(s)" % len(facts["indirect"]))
    if first["verdict"] in ("equivalent", "not-needed"):
        why.append("first reading says %s" % first["verdict"])
    root = under_critical(nodes, addr, critical)
    if root:
        why.append("under the play-critical root %s" % root)
    return why


EXE_KEYS = ("summary", "branches", "fields", "callees", "indirect_calls", "inferred", "prior")
CMP_KEYS = ("paragon", "verdict", "daolib_handoff", "shader_handoff", "differences")


def half_path(kind, addr):
    d = os.path.join(CACHE, kind)
    os.makedirs(d, exist_ok=True)
    return os.path.join(d, addr + ".json")


def write_json(path, value):
    with open(path + ".tmp", "w", encoding="utf-8") as f:
        json.dump(value, f, indent=1)
    os.replace(path + ".tmp", path)


def get_exe(addr):
    """The stored exe reading of a function, or None."""
    p = half_path("exe", addr)
    if not os.path.isfile(p):
        return None
    with open(p, encoding="utf-8") as f:
        return json.load(f)


def put_exe(addr, answer, readings, targets, unresolved, why, source):
    """Store the exe half; a reading of more readers replaces one of fewer, never the reverse."""
    old = get_exe(addr)
    if old and old["readings"] > readings:
        return
    write_json(half_path("exe", addr), {"address": addr, "name": answer.get("name"), "exe": {k: answer.get(k) for k in EXE_KEYS},
                                        "readings": readings, "targets": targets, "unresolved": unresolved,
                                        "double_read": why, "source": source})


def file_hashes(snap, paths):
    """path -> sha1 of its content in the snapshot (None when it is not there)."""
    out = {}
    for p in sorted(paths):
        f = os.path.join(snap, p.replace("/", os.sep))
        out[p] = hashlib.sha1(open(f, "rb").read()).hexdigest() if os.path.isfile(f) else None
    return out


def rests_on(answer, hits):
    """The files a comparison rests on: those its answer cites, and those that cite the function now."""
    cited = {p["file"] for p in answer.get("paragon") or []}
    core = ((answer.get("daolib_handoff") or {}).get("core") or "").rsplit(":", 1)[0]
    return cited | {h.split(":", 1)[0] for h in hits} | ({core} if core.startswith("daolib/") else set())


def get_cmp(addr, snap, hits):
    """The newest stored comparison whose files are all unchanged in this snapshot, with every file that cites the
    function now among them; else None."""
    p = half_path("cmp", addr)
    if not os.path.isfile(p):
        return None
    with open(p, encoding="utf-8") as f:
        recs = json.load(f)
    now = {h.split(":", 1)[0] for h in hits}
    for r in reversed(recs):
        if now <= set(r["files"]) and file_hashes(snap, r["files"]) == r["files"]:
            return r
    return None


def put_cmp(addr, snap, answer, hits, source):
    p = half_path("cmp", addr)
    recs = json.load(open(p, encoding="utf-8")) if os.path.isfile(p) else []
    files = file_hashes(snap, rests_on(answer, hits))
    recs = [r for r in recs if r["files"] != files] + [{"files": files, "cmp": {k: answer.get(k) for k in CMP_KEYS},
                                                         "source": source}]
    write_json(p, recs[-20:])


def compose(ex, cmp, addr):
    return dict(ex["exe"], address=addr, name=ex.get("name"), **cmp)


CMP_SYSTEM = """You compare ONE function of Dragon Age: Origins' exe (DAOrigins.exe, GOG 1.05), already read, against
Paragon, its Rust port. The function's exe reading in the message was settled by independent readers and checked
against the instructions: take it as the exe's behaviour, and do not read the exe again (you have no Ghidra tools).

1. Find where Paragon (crates/core is the rules, crates/paragon/src the app, native/ the shim) or DAOLib's core
   (daolib/src/dao/core, which Paragon calls through the shim) does this function's work, in the snapshot at {snap}.
   Cite code lines (.rs, .cpp, .h), not comments. The script's grep and the lines around each hit are in the message.
2. Verdict, judged by what a player or a state diff of the two games would see:
   - equivalent: every observable the same; the structure may differ (an idiomatic port is expected to);
   - different: a condition, value, order of effects or timing that would be seen differs;
   - missing: Paragon does not do it;  not-needed: nothing observable depends on it;
   - daolib: the work belongs in DAOLib core; give core's file:line, or what core lacks, in daolib_handoff;
   - shader: the work is a draw call whose shader decides it; name the family and pass in shader_handoff.
3. A difference names its observable and the instruction of this function it rests on (vanilla_address, one of the
   branch or call sites in the reading). A structural difference with no observable is not a difference.

Answer with the JSON object only."""

CMP_PROMPT = """Function: {addr} {name}.

Its settled exe reading:
{exe}

The snapshot's lines citing this function:
{candidates}

The snapshot's code around each citation:
{around}
{retry}"""


def cmp_schema():
    full = json.load(open(SCHEMA, encoding="utf-8"))
    keep = ("address",) + CMP_KEYS
    return json.dumps(dict(full, properties={k: v for k, v in full["properties"].items() if k in keep},
                           required=[k for k in full["required"] if k in keep]))


def fill_literals(ex, facts):
    """Branches stored before the schema asked for literals get the operands of the instruction feeding their jump."""
    dl = rules.parse_dis(facts.get("disassembly"))
    for b in ex["exe"].get("branches") or []:
        if not b.get("literals") and b.get("operator") != "switch" and is_addr(b.get("address", "")):
            i = rules.flag_setter(dl, int(b["address"], 16))
            if i is not None:
                b["literals"] = rules.split_ins(dl[i][1])[1]
    return ex


NEUTRAL_CMP = {"paragon": [], "verdict": "missing", "daolib_handoff": {"core": "", "lacks": ""},
               "shader_handoff": {"family": "", "pass": ""}, "differences": []}


def recheck(addr, facts, ex, info, opts):
    """The comparison half again, by one reader given the settled exe reading: asked, checked as a whole answer (the exe
    half included, so every rule applies) and sent back until it is complete or the retries are spent."""
    retry, cost, errors, answer = "", 0.0, [], None
    ex = fill_literals(ex, facts)
    stale = check(addr, facts, compose(ex, dict(NEUTRAL_CMP), addr), info, set())[0]  # the exe half's own, not this reader's
    attempt = 0
    for attempt in range(opts["retries"] + 1):
        msg = CMP_PROMPT.format(addr=addr, name=facts["name"], exe=json.dumps(ex["exe"], indent=1)[:60000],
                                candidates="\n".join(info["candidates"]) or "(no line cites it)",
                                around=around(info["snap"], info["candidates"]), retry=retry)
        try:
            got, c = ask((CMP_SYSTEM.format(snap=info["snap"]), msg), info["snap"], opts["model"], opts["max_turns"], addr,
                         schema=cmp_schema(), tools=["Read", "Grep", "Glob"])
            cost += c
            answer = compose(ex, {k: got.get(k) for k in CMP_KEYS}, addr)
            errors = [e for e in check(addr, facts, answer, info, set())[0] if e not in stale]
        except LimitHit:
            raise
        except Exception as e:  # a crash is an error to retry, not a pass
            cost += getattr(e, "cost", 0.0)
            errors = ["The run failed: %s" % e]
        if not errors:
            break
        retry = ("\nYOUR PREVIOUS ANSWER WAS INCOMPLETE. Fix all of these and answer again:\n- " + "\n- ".join(errors)
                 + "\n\nYour previous answer:\n" + json.dumps({k: (answer or {}).get(k) for k in CMP_KEYS}, indent=1)[:30000] + "\n")
    return {"answer": answer, "errors": errors, "cost": cost, "attempts": attempt + 1, "exe_stale": stale}


def cmd_migrate(a):
    """Every answer read so far into the two halves: the per-commit answers caches (exe half by address, the most readers
    winning; comparison with the file hashes at the commit it was read at, from git), so nothing read is paid again."""
    if a.run:
        state = load(a.run)
        n = 0
        for k, v in sorted(state["nodes"].items()):
            rs = [r for r in v.get("readings") or [] if r]
            if v["status"] == "done" and v.get("answer") and len(rs) >= 2:
                put_exe(k, v["answer"], len(rs), v.get("targets") or {}, v.get("unresolved") or [], v.get("double_read") or [],
                        "migrated from run " + os.path.basename(a.run.rstrip("\\/")))
                facts = _cached("facts", k) or {}
                put_cmp(k, state["snapshot"], v["answer"], candidates(state["snapshot"], k, facts.get("name") or v.get("name")),
                        "migrated from run " + os.path.basename(a.run.rstrip("\\/")))
                n += 1
        return print("migrated %d settled answers of %s" % (n, a.run))
    root = os.path.join(CACHE, "answers")
    n_exe = n_cmp = 0
    for d in sorted(os.listdir(root), key=lambda d: os.path.getmtime(os.path.join(root, d))):
        commit, dl = d.split("-", 1)
        for fn in sorted(os.listdir(os.path.join(root, d))):
            if not fn.endswith(".json"):
                continue
            addr = fn[:-5]
            hit = json.load(open(os.path.join(root, d, fn), encoding="utf-8"))
            ans = hit["answer"]
            put_exe(addr, ans, hit["readings"], hit.get("targets") or {}, hit.get("unresolved") or [], hit.get("double_read") or [],
                    "migrated from answers/" + d)
            n_exe += 1
            files = {}
            for path in rests_on(ans, []):
                repo, rel, ref = (DAOLIB, path[len("daolib/"):], dl) if path.startswith("daolib/") else (REPO, path, commit)
                try:
                    blob = subprocess.run(["git", "-C", repo, "show", "%s:%s" % (ref, rel)], check=True, capture_output=True).stdout
                    files[path] = hashlib.sha1(blob).hexdigest()
                except (subprocess.CalledProcessError, OSError):
                    files[path] = None
            p = half_path("cmp", addr)
            recs = json.load(open(p, encoding="utf-8")) if os.path.isfile(p) else []
            if not any(r["files"] == files for r in recs):
                recs.append({"files": files, "cmp": {k: ans.get(k) for k in CMP_KEYS}, "source": "migrated from answers/" + d})
                write_json(p, recs[-20:])
                n_cmp += 1
    print("migrated: %d exe readings stored (most readers kept), %d comparisons" % (n_exe, n_cmp))


def reading(addr, facts, info, opts, start_text=""):
    """One reader: asked, checked and sent back until the answer is complete or the retries are spent."""
    dumped, retry_text, answer, errors, derived, cost = set(), start_text, None, [], None, 0.0
    attempt = 0
    for attempt in range(opts["retries"] + 1):
        try:
            answer, c = ask(build_prompt(addr, facts, info, retry_text), info["snap"], info["model"], opts["max_turns"], addr)
            cost += c
            errors, derived = check(addr, facts, answer, info, dumped)
            errors += extras.prior_errors(addr, facts, answer, info.get("prior"))
        except LimitHit:
            raise
        except Exception as e:  # a crash is an error to retry, not a pass
            cost += getattr(e, "cost", 0.0)
            errors = ["The run failed: %s" % e]
        if not errors:
            break
        retry_text = ("\nYOUR PREVIOUS ANSWER (below) WAS INCOMPLETE. Fix all of these and answer again in full:\n- "
                      + "\n- ".join(errors) + "\n\nYour previous answer:\n" + json.dumps(answer, indent=1)[:40000] + "\n")
    return {"answer": answer, "errors": errors, "derived": derived, "attempts": attempt + 1, "cost": cost,
            "retried_with_answer": attempt > 0}


def sweep_context(state, addr, facts):
    """What a sweep's reading is given beyond the function: the settled readings of its callees in the set, the branch each
    stored caller reaches it from, and for each callee outside the set the #351 sentence (its decompile is in the prompt's
    audited callees)."""
    nodes, text = state["nodes"], ""
    node = nodes[addr]
    audits = {d: digest(nodes[d]) for d in node.get("deps", ()) if nodes[d]["status"] == "done"}
    if audits:
        text += ("\nThe callees in this sweep have been read already; their settled readings are here, for reference (the exe "
                 "is still the authority):\n" + json.dumps(audits, indent=1)[:30000] + "\n")
    callers = extras.caller_context(sys.modules[__name__], addr, facts)
    if callers:
        text += ("\nCallers already read, and where each calls this function from (what is above it: order and timing):\n"
                 + json.dumps(callers, indent=1)[:10000] + "\n")
    outside = [{"callee": c["address"], "name": c["name"], "systematic_reading": priors()[c["address"]]["behaviour"]}
               for c in facts["callees"] if disposition(c) != "library" and c["address"] not in nodes and c["address"] in priors()]
    if outside:
        text += ("\nCallees outside this sweep, with the systematic reading's (#351) sentence for each (a claim; their decompiles are "
                 "in the audited callees above):\n" + json.dumps(outside, indent=1)[:10000] + "\n")
    return text


def work(run, addr, opts):
    """One node, under the address's lock when a reading may be paid for: a run about to read what another live run is
    reading waits for it, then takes the stored result (extras.acquire)."""
    if get_exe(addr):
        return work_locked(run, addr, opts)
    name = os.path.basename(run.rstrip("\/"))
    try:
        extras.acquire(CACHE, addr, name)  # False: another run held it and has finished, work_locked then finds its result
        return work_locked(run, addr, opts)
    finally:
        extras.release(CACHE, addr)


def missing_by_script(run, addr, facts, ex, why, **kw):
    """A node the script gives verdict missing itself, no comparison agent: the exe reading stands as stored."""
    return finish(run, addr, status="done", name=facts["name"], answer=compose(ex, dict(NEUTRAL_CMP), addr), readings=[],
                  targets=ex["targets"], unresolved=ex["unresolved"], cached=True, facts=facts, double_read=ex.get("double_read") or [],
                  skipped_comparison=why, **kw)


def work_locked(run, addr, opts):
    with LOCK:
        state = load(run)
        node = json.loads(json.dumps(state["nodes"][addr]))
    snap = state["snapshot"]
    mode = state.get("readings", "auto") if opts["readings"] is None else opts["readings"]
    n = 2 if mode == "auto" else mode  # auto asks for the first reading and decides on the second after it
    critical = set(state.get("critical") or [])
    facts = exe().facts(addr)
    if facts is None:
        return finish(run, addr, status="failed", error=["no function at this address in Ghidra"])
    node["name"] = facts["name"]
    sc = rules.scope(facts["name"], facts, node.get("subsystem") or (ledger(state["snapshot"]).get(addr) or {}).get("subsystem"), LIBRARY)
    if sc:
        return finish_scoped(run, addr, facts, sc)
    row = ledger(snap).get(addr)
    ledger_read = (row or {}).get("state") == "read"
    if ledger_read and extras.cited_by_address(candidates(snap, addr, facts["name"]), addr):
        ledger_read = False  # Paragon cites it: the row is wrong, so the function is audited and the report says so
        with LOCK:
            st = load(run)
            st["nodes"][addr]["ledger_row_wrong"] = "ledger says read, not ported; Paragon cites the address"
            save(run, st)
    if ledger_read:  # read, not ported: the ledger's verdict is missing; only the future port's spec needs a reading
        mode, n = 1, 1
    ex = None if node.get("context") else get_exe(addr)
    if ex and ledger_read:
        return missing_by_script(run, addr, facts, ex, "ledger: read, not ported")
    if ex:
        why = ex.get("double_read") or []
        if mode == "auto":
            usable = ex["readings"] >= 2 or not double_reasons(facts, compose(ex, {k: None for k in CMP_KEYS}, addr),
                                                               state["nodes"], addr, critical, opts["opus_over"])
        else:
            usable = ex["readings"] >= n
        if not usable:
            ex = None
    if ex:
        hits = candidates(snap, addr, facts["name"])
        rec = get_cmp(addr, snap, hits)
        if rec:
            return finish(run, addr, status="done", name=facts["name"], answer=compose(ex, rec["cmp"], addr), readings=[],
                          targets=ex["targets"], unresolved=ex["unresolved"], cached=True, facts=facts, double_read=why)
        if not hits:  # nothing in the snapshot cites it: no comparison agent, the verdict is missing
            put_cmp(addr, snap, dict(NEUTRAL_CMP), hits, "no candidate at " + state["commit"][:10])
            return missing_by_script(run, addr, facts, ex, "no Paragon file cites it")
        info = {"snap": snap, "readings": 1, "ledger": row, "via": node.get("via", []), "candidates": hits,
                "context": None, "vtables": None, "model": opts["model"]}
        r = recheck(addr, facts, ex, info, opts)
        if r["errors"]:
            return finish(run, addr, status="failed", name=facts["name"], error=r["errors"], cost=r["cost"],
                          attempts=[r["attempts"]], recheck=True)
        put_cmp(addr, snap, r["answer"], hits, "recheck at " + state["commit"][:10])
        return finish(run, addr, status="done", name=facts["name"], answer=r["answer"], readings=[], targets=ex["targets"],
                      unresolved=ex["unresolved"], cost=r["cost"], attempts=[r["attempts"]], facts=facts, double_read=why,
                      recheck=True, exe_stale=r["exe_stale"], error=None)
    cls = facts["name"].rsplit("::", 1)[0] if "::" in facts["name"] else None
    info = {"snap": snap, "readings": n, "ledger": row, "via": node.get("via", []),
            "candidates": candidates(snap, addr, facts["name"]), "context": node.get("context"),
            "sweep_context": sweep_context(state, addr, facts) if state.get("sweep") else "", "prior": priors().get(addr),
            "vtables": exe().vtables([cls]).get(cls) if cls and needed_sites(facts) else None,
            "model": opts["big_model"] if facts["instructions"] > opts["opus_over"] else opts["model"]}
    drafts = node.get("drafts") or [None] * n
    start = ["\nYour earlier answer, to be revised with the audits above:\n" + json.dumps(d, indent=1)[:40000] + "\n" if d else ""
             for d in drafts] + [""] * n
    why = [] if mode != 2 else ["--readings 2"]
    if mode == "auto":
        rs = [reading(addr, facts, info, opts, start[0])]
        if not rs[0]["errors"]:
            why = double_reasons(facts, rs[0]["answer"], state["nodes"], addr, critical, opts["opus_over"])
            if why:
                rs.append(reading(addr, facts, info, opts, start[1]))
    else:
        with concurrent.futures.ThreadPoolExecutor(max_workers=n) as pool:
            rs = list(pool.map(lambda k: reading(addr, facts, info, opts, start[k]), range(n)))
    n = len(rs)
    cost = sum(r["cost"] for r in rs)
    attempts = [r["attempts"] for r in rs]
    retried = any(r["retried_with_answer"] for r in rs)
    if any(r["errors"] for r in rs):
        return finish(run, addr, status="failed", name=facts["name"], error=[e for r in rs for e in r["errors"]],
                      readings=[r["answer"] for r in rs], cost=cost, attempts=attempts, model=info["model"], retried=retried)
    waits = sorted({w for r in rs for w in r["derived"]["waits"]} - set(info.get("context") or {}) - {addr})
    if waits and node.get("reasks", 0) < MAX_REASKS:
        return finish(run, addr, status="pending", name=facts["name"], waits_on=waits, drafts=[r["answer"] for r in rs],
                      cost=cost, attempts=attempts, model=info["model"], retried=retried, facts=facts, double_read=why)
    rec = None
    if n == 2:
        dis = compare_readings((rs[0]["answer"], rs[0]["derived"]), (rs[1]["answer"], rs[1]["derived"]), facts, line_source(snap))[0]
        if dis:
            rec = {"first": [list(map(str, d)) for d in dis]}

            def again(k):
                lines = ["- %s: yours %s; the other reading's %s" % (w, (x, y)[k], (y, x)[k]) for w, x, y in dis]
                text = ("\nAN INDEPENDENT READING OF THIS FUNCTION DISAGREES WITH YOURS on these points. Re-read those "
                        "instructions in the disassembly; keep yours where the exe supports it, change it where it does not, "
                        "and answer again in full:\n" + "\n".join(lines) + "\n\nYour answer:\n"
                        + json.dumps(rs[k]["answer"], indent=1)[:40000] + "\n")
                return reading(addr, facts, info, opts, text)
            with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
                rs2 = list(pool.map(again, range(2)))
            cost += sum(r["cost"] for r in rs2)
            attempts += [r["attempts"] for r in rs2]
            if any(r["errors"] for r in rs2):
                return finish(run, addr, status="failed", name=facts["name"], error=[e for r in rs2 for e in r["errors"]],
                              readings=[r["answer"] for r in rs2], cost=cost, attempts=attempts, reconcile=rec, model=info["model"])
            dis = compare_readings((rs2[0]["answer"], rs2[0]["derived"]), (rs2[1]["answer"], rs2[1]["derived"]), facts, line_source(snap))[0]
            rec["after"] = [list(map(str, d)) for d in dis]
            if dis:
                return finish(run, addr, status="failed", name=facts["name"], readings=[r["answer"] for r in rs2],
                              error=["The two readings still disagree: " + "; ".join("%s: %s / %s" % d for d in dis)],
                              cost=cost, attempts=attempts, reconcile=rec, model=info["model"])
            rs = rs2
    settled = []
    if n == 2:
        _, sa, sb, settled = compare_readings((rs[0]["answer"], rs[0]["derived"]), (rs[1]["answer"], rs[1]["derived"]), facts,
                                         line_source(snap))
        answer = merge(sa, sb, facts)
    else:
        answer = rs[0]["answer"]
    targets = union_targets(rs[0]["derived"]["targets"], rs[-1]["derived"]["targets"])
    resolved = {s for s, t in targets.items() if t}
    unresolved = list({u["site"]: u for r in rs for u in r["derived"]["unresolved"] if u["site"] not in resolved}.values())
    if ledger_read:  # the future port's spec: the reading is kept, the ledger's verdict stands, no comparison is stored
        put_exe(addr, answer, n, targets, unresolved, ["read for the future port's spec (ledger: read, not ported)"],
                "read for spec at " + state["commit"][:10])
        answer = compose(get_exe(addr), dict(NEUTRAL_CMP), addr)
        return finish(run, addr, status="done", name=facts["name"], answer=answer, readings=[r["answer"] for r in rs],
                      targets=targets, unresolved=unresolved, cost=cost, attempts=attempts, reconcile=rec, model=info["model"],
                      retried=retried, facts=facts, settled=settled, double_read=[], skipped_comparison="ledger: read, not ported")
    put_exe(addr, answer, n, targets, unresolved, why if n == 2 else [], "read at " + state["commit"][:10])
    put_cmp(addr, snap, answer, info["candidates"], "read at " + state["commit"][:10])
    return finish(run, addr, status="done", name=facts["name"], answer=answer, readings=[r["answer"] for r in rs],
                  targets=targets, unresolved=unresolved, cost=cost, attempts=attempts, reconcile=rec, model=info["model"],
                  retried=retried, facts=facts, settled=settled, double_read=why if n == 2 else [])


def compare_readings(a, b, facts, source=None):
    """rules.compare with the stored values of memory operands, read from the exe (cached by address)."""
    return rules.compare(a, b, facts, source, values=lambda addr: exe().consts([addr]).get(addr))


def line_source(snap):
    """A reader of a snapshot's source line, for the rule that asks whether a Paragon citation calls the shim."""
    cache = {}

    def source(file, line):
        if file not in cache:
            try:
                with open(os.path.join(snap, file), encoding="utf-8", errors="replace") as f:
                    cache[file] = f.read().splitlines()
            except OSError:
                cache[file] = []
        lines = cache[file]
        return lines[line - 1] if 0 < line <= len(lines) else ""
    return source


def scoped_fields(facts, sc):
    kind, rule, note = sc
    if kind == "stop":
        return {"status": "stopped", "scope_rule": rule, "scope_note": note}
    verdict = "daolib" if kind == "auto-daolib" else "not-needed"
    lacks = "not read: " + note if verdict == "daolib" else ""
    ans = rules.blank_answer(facts["address"], facts["name"], verdict, "Not read by an agent (scope by name, rule %s): %s." % (rule, note), lacks)
    return {"status": "done", "answer": ans, "readings": [], "targets": {}, "unresolved": [], "double_read": [],
            "scope_rule": rule, "scope_note": note}


def finish_scoped(run, addr, facts, sc):
    """A function the name settles before any agent: stopped, or done at once with an auto verdict. Nothing it calls is queued."""
    kw = scoped_fields(facts, sc)
    with LOCK:
        state = load(run)
        n = state["nodes"][addr]
        n.update(name=facts["name"], **kw)
        n["attempts"] = n.get("attempts") or []
        save(run, state)
    return addr, kw["status"]


def third(run, addr, opts):
    """A third, blind reading on the big model of a failed node, given only the residual factual disagreements (no reading's
    answer). It is reconciled mechanically with each of the first two; the node is done when the third agrees completely with
    one of them (every disputed point then stands on two of three readings, the answer from that pair), else it goes to the
    report's unresolved list, for a deeper read."""
    with LOCK:
        state = load(run)
        node = json.loads(json.dumps(state["nodes"][addr]))
    snap, src = state["snapshot"], line_source(state["snapshot"])
    facts = exe().facts(addr)
    A, B = node["readings"][:2]
    pair = lambda x, y: compare_readings((x, {"targets": {}}), (y, {"targets": {}}), facts, src)  # noqa: E731
    dis0, sa, sb, notes0 = pair(A, B)
    if not dis0:  # the two now agree under the current rules (the failure was an indirect site's or an older rule's)
        settled = merge(sa, sb, facts)
        put_exe(addr, settled, 2, node.get("targets") or {}, node.get("unresolved") or [], ["--readings 2"],
                "agreed at " + state["commit"][:10])
        put_cmp(addr, snap, settled, candidates(snap, addr, facts["name"]), "agreed at " + state["commit"][:10])
        return finish(run, addr, status="done", name=facts["name"], answer=settled, readings=[A, B], targets={},
                      unresolved=[], settled=notes0, facts=facts, error=None)
    cls = facts["name"].rsplit("::", 1)[0] if "::" in facts["name"] else None
    info = {"snap": snap, "readings": 1, "ledger": ledger(snap).get(addr), "via": node.get("via", []),
            "candidates": candidates(snap, addr, facts["name"]), "context": None,
            "vtables": exe().vtables([cls]).get(cls) if cls and needed_sites(facts) else None, "model": opts["big_model"]}
    text = ("\nTWO INDEPENDENT READINGS OF THIS FUNCTION DISAGREE ON THESE FACTS ONLY. You are a third reader, blind to their "
            "answers: read the function whole, answer in full, and settle each point below from the instructions:\n"
            + "\n".join("- %s: one reading says %s, the other %s" % tuple(d) for d in dis0) + "\n")
    r = reading(addr, facts, info, opts, text)
    if r["errors"]:
        return finish(run, addr, status="failed", name=facts["name"], readings=[A, B], third_error=r["errors"],
                      person_only=True, cost=r["cost"], attempts=[r["attempts"]])
    C = r["answer"]
    for X in (A, B):
        dis, sa, sc, notes = pair(X, C)
        if not dis:
            settled = merge(sa, sc, facts)
            put_exe(addr, settled, 3, node.get("targets") or {}, node.get("unresolved") or [], ["third reading"],
                    "2 of 3 at " + state["commit"][:10])
            put_cmp(addr, snap, settled, info["candidates"], "2 of 3 at " + state["commit"][:10])
            return finish(run, addr, status="done", name=facts["name"], answer=merge(sa, sc, facts), readings=[A, B, C],
                          targets={}, unresolved=[], third=True, settled=notes, cost=r["cost"], attempts=[r["attempts"]],
                          facts=facts, error=None)
    return finish(run, addr, status="failed", name=facts["name"], readings=[A, B, C], person_only=True,
                  third_points=[list(map(str, d)) for d in dis0], cost=r["cost"], attempts=[r["attempts"]],
                  error=["unresolved: three readings, no two agree, and the instruction and the stored values do not settle: "
                         + "; ".join("%s: %s / %s" % tuple(d) for d in dis0)])


def name_prescope(name):
    """The name-only part of rules.scope, applied when a callee is queued (its name comes with the parent's call graph),
    so a file-format reader or a stopped name costs no facts and no agent. None, or (status, rule, note)."""
    if not name:
        return None
    if rules.daolib_owned(name):
        return "stopped", "daolib-prefix", "name is a file-format reader DAOLib core does (verdict daolib, no agent)"
    for r in rules.STOP_NAMES:
        if re.search(r, name):
            return "stopped", "stop-name", "name matches %s" % r
    if LIBRARY.match(name):
        return "stopped", "library", "name is library plumbing"
    return None


DECIDED = ("not-needed", "replaced")


def ledger_prescope(state, child):
    """A callee the ledger has already decided (not-needed or replaced) is stopped without a reading when the run skips
    decided functions (new runs do; `run --skip-decided` turns it on for an older run): the audit's two readings then
    go to what Paragon ports. None, or (status, rule, note)."""
    if not state.get("skip_decided"):
        return None
    row = ledger(state["snapshot"]).get(child) or {}
    if row.get("state") in DECIDED:
        return "stopped", "ledger", "the ledger has it %s (%s)" % (row["state"], (row.get("note") or "")[:80])
    return None


def add_child(state, child, parent, when, forced=False, name=None):
    nodes = state["nodes"]
    via = {"parent": parent, "parent_name": nodes[parent].get("name"), "when": when}
    if child in nodes:
        if parent not in [v["parent"] for v in nodes[child].setdefault("via", [])]:
            nodes[child]["via"].append(via)
        if forced and nodes[child]["status"] == "stopped":
            nodes[child]["status"] = "queued"
        return
    sub = (ledger(state["snapshot"]).get(child) or {}).get("subsystem")
    status = "stopped" if sub in state["stop"] and not forced else "queued"
    node = {"status": status, "depth": nodes[parent].get("depth", 0) + 1, "via": [via], "subsystem": sub,
            "attempts": []}
    pre = None if forced else (name_prescope(name) or ledger_prescope(state, child)
                               or extras.kind_prescope(priors(), child, ledger(state["snapshot"]).get(child)))
    if pre:
        node.update(status=pre[0], name=name, scope_rule=pre[1], scope_note=pre[2])
    nodes[child] = node


def finish(run, addr, status, facts=None, **kw):
    """Writes a node's outcome and, when done, queues what it reaches; or, when pending, what it waits for."""
    with LOCK:
        state = load(run)
        n = state["nodes"][addr]
        prev_attempts = n.get("attempts") or []
        n.update(kw)
        n["status"] = status
        n["attempts"] = prev_attempts + [kw.get("attempts", [])]
        n["cost_total"] = n.get("cost_total", 0.0) + kw.get("cost", 0.0)
        if status == "pending":
            for w in kw["waits_on"]:
                add_child(state, w, addr, "an inference of this function names it", forced=True)
        if status == "done":
            n.pop("drafts", None)
            if not state.get("no_expand"):
                when = {hexaddr(c["address"]): c["reached_when"] for c in kw["answer"]["callees"] if is_addr(c["address"])}
                for c in facts["callees"]:
                    if disposition(c) == "audit":
                        add_child(state, c["address"], addr, when.get(c["address"], "?"), name=c.get("name"))
                tg = sorted({t for ts in kw["targets"].values() for t in ts})
                fs = exe().funcs(tg) if tg else {}
                for site, ts in kw["targets"].items():
                    for t in ts:
                        if fs[t].get("function") and disposition(fs[t]) == "audit":
                            add_child(state, t, addr, "through the indirect call at %s" % site, name=fs[t].get("name"))
        save(run, state)
    return addr, status


# ---------------------------------------------------------------- the scheduler

def promote(state):
    """Pending nodes whose waits are all finished go back in the queue, with those audits attached."""
    nodes = state["nodes"]
    for k, v in nodes.items():
        if v["status"] == "pending" and all(nodes[w]["status"] in TERMINAL for w in v["waits_on"]):
            v.setdefault("context", {}).update({w: digest(nodes[w]) for w in v["waits_on"]})
            v["status"], v["reasks"] = "queued", v.get("reasks", 0) + 1


def break_cycle(state):
    """Nothing runs or waits in the queue, yet nodes wait on each other: ask them again with what there is."""
    nodes = state["nodes"]
    for k, v in nodes.items():
        if v["status"] == "pending":
            v.setdefault("context", {}).update({w: digest(nodes[w]) if nodes[w]["status"] != "pending" else
                                                {"name": nodes[w].get("name"), "status": "pending (a cycle)",
                                                 "draft": (nodes[w].get("drafts") or [None])[0]} for w in v["waits_on"]})
            v["status"], v["reasks"], v["cycle"] = "queued", v.get("reasks", 0) + 1, True


def opts_of(a):
    readings = None if a.readings is None else a.readings if a.readings == "auto" else int(a.readings)
    return {"readings": readings, "retries": a.retries, "model": a.model, "big_model": a.big_model,
            "opus_over": a.opus_over, "max_turns": a.max_turns}


def cmd_run(a):
    opts = opts_of(a)
    state = load(a.run)
    BUDGET.cap, BUDGET.spent, BUDGET.inflight = a.budget, extras.cost_of(state["nodes"]), {}
    BUDGET.measure(state["nodes"])
    if a.third:
        todo = [k for k, v in sorted(state["nodes"].items()) if v["status"] == "failed" and len(v.get("readings") or []) == 2
                and None not in v["readings"] and not v.get("person_only")]

        def gated(k):  # the same cap as a run: a third reading starts only when the budget has room for it
            if not BUDGET.try_start(k):
                return k, "deferred (the budget has no room for another reading)"
            try:
                return third(a.run, k, opts)
            finally:
                BUDGET.end(k)
        with concurrent.futures.ThreadPoolExecutor(max_workers=a.workers) as pool:
            for k, status in pool.map(gated, todo):
                print(time.strftime("%H:%M:%S"), k, "third reading:", status, flush=True)
        return cmd_status(a)
    with LOCK:
        state = load(a.run)
        for v in state["nodes"].values():
            if v["status"] in ("running", "deferred") or (a.retry_failed and v["status"] == "failed"):  # asked again
                v["status"] = "queued"
        if a.skip_decided:
            state["skip_decided"] = True
        for k, v in state["nodes"].items():  # a decided callee still queued is stopped unread (roots are always read)
            pre = (ledger_prescope(state, k) or extras.kind_prescope(priors(), k, ledger(state["snapshot"]).get(k)))                 if v["status"] in ("queued", "failed") and v.get("depth", 0) > 0 else None
            if pre:
                v.update(status=pre[0], scope_rule=pre[1], scope_note=pre[2])
        promote(state)
        save(a.run, state)
    started = 0
    limit_msg = [""]
    halted = None
    read_here = []  # the nodes an agent read in this invocation: the scope check's sample
    with concurrent.futures.ThreadPoolExecutor(max_workers=a.workers) as pool:
        running = {}
        while True:
            with LOCK:
                state = load(a.run)
                promote(state)
                nodes = state["nodes"]
                awaited = {w for v in nodes.values() if v["status"] == "pending" for w in v["waits_on"]}
                sweep = state.get("sweep")  # a sweep reads callees first: a function waits for the callees in the set
                queued = sorted((k for k, v in nodes.items() if v["status"] == "queued" and k not in running
                                 and (not sweep or all(nodes[d]["status"] in TERMINAL for d in v.get("deps", ())))),
                                key=lambda k: (k not in awaited, nodes[k].get("reasks", 0) == 0,
                               rules.rank(nodes[k].get("subsystem")),
                               (not nodes[k].get("issue"), -nodes[k].get("callers", 0), nodes[k].get("order", 0)) if sweep
                               else (0, nodes[k]["depth"], 0), k))
                if not queued and not running and any(v["status"] == "pending" for v in nodes.values()) \
                        and (a.limit is None or started < a.limit):
                    break_cycle(state)
                    queued = sorted(k for k, v in nodes.items() if v["status"] == "queued")
                save(a.run, state)
            BUDGET.measure(nodes)
            spent = BUDGET.spent  # every call paid so far, those of the functions in flight and of failed calls included
            if not a.past_checkpoint and not halted:
                quarter = None if a.budget is None else a.budget / 4
                if quarter is not None and (spent >= quarter or (running and BUDGET.would_pass(quarter))):
                    halted = "checkpoint: $%.2f spent and $%.2f expected of the %d in flight (about $%.2f each), a quarter of the $%.2f budget" % (
                        spent, BUDGET.expected(), len(running), BUDGET.per_function, a.budget)
                share = sum(1 for k in read_here if nodes[k].get("answer", {}).get("verdict") == "not-needed") / max(1, len(read_here))
                if len(read_here) >= MIN_SCOPE_SAMPLE and share > a.max_not_needed:
                    halted = "scope: %.0f%% of the %d functions read in this run are not-needed (limit %.0f%%)" % (
                        100 * share, len(read_here), 100 * a.max_not_needed)
            if halted:
                queued = []  # nothing new starts; what runs finishes, the queue stays for the next run
            if a.budget is not None and BUDGET.would_pass() and queued:
                if not running:
                    with LOCK:
                        state = load(a.run)
                        for k in queued:
                            state["nodes"][k]["status"] = "deferred"
                        save(a.run, state)
                    print("budget of $%.2f reached ($%.2f spent, about $%.2f a function); %d deferred to the next run" % (
                        a.budget, spent, BUDGET.per_function, len(queued)))
                queued = []
            while queued and len(running) < a.workers and (a.limit is None or started < a.limit or nodes[queued[0]].get("reasks")):
                k = queued[0]
                # The checkpoint's quarter bounds starts too (a run that checks only between completions starts `workers`
                # functions at once); with nothing in flight, one function may start under it (the checkpoint is a review point).
                quarter = a.budget / 4 if a.budget is not None and not a.past_checkpoint else None
                if not BUDGET.try_start(k, a.budget if quarter is None else quarter,
                                        force=quarter is not None and not running and BUDGET.spent < quarter):
                    break
                queued.pop(0)
                with LOCK:
                    state = load(a.run)
                    state["nodes"][k]["status"] = "running"
                    save(a.run, state)
                if STOP.is_set():
                    with LOCK:
                        state = load(a.run)
                        state["nodes"][k]["status"] = "queued"
                        save(a.run, state)
                    break
                running[k] = pool.submit(work, a.run, k, opts)
                started += 1
            if not running:
                break
            finished, _ = concurrent.futures.wait(running.values(), return_when=concurrent.futures.FIRST_COMPLETED)
            for k in [k for k, f in running.items() if f in finished]:
                f = running.pop(k)
                BUDGET.end(k)
                try:
                    _, status = f.result()
                except LimitHit as e:
                    with LOCK:
                        state = load(a.run)
                        state["nodes"][k]["status"] = "queued"
                        save(a.run, state)
                    status = "queued again (usage limit)"
                    limit_msg[0] = str(e)
                except Exception as e:
                    with LOCK:
                        state = load(a.run)
                        state["nodes"][k].update(status="failed", error=[repr(e)])
                        save(a.run, state)
                    status = "failed"
                print(time.strftime("%H:%M:%S"), k, status, flush=True)
                with LOCK:
                    n = load(a.run)["nodes"][k]
                if status == "done" and not n.get("cached") and n.get("cost", 0) > 0:
                    read_here.append(k)
    cmd_status(a)
    if STOP.is_set():
        print("STOPPED: usage limit hit (%s). Nothing was marked failed for it; rerun when the limit resets." % limit_msg[0][-300:])
        sys.exit(4)
    if halted:
        state = load(a.run)
        mix = verdict_mix(state["nodes"])
        print("HALTED (%s). Verdict mix so far: %s. %d queued. Review the scope or the plan, then `run --past-checkpoint`." % (
            halted, ", ".join("%s %d" % kv for kv in sorted(mix.items())) or "none", counts(state).get("queued", 0)))
        sys.exit(3)


def verdict_mix(nodes):
    return extras.verdict_mix(nodes)


MIN_SCOPE_SAMPLE = 10  # functions read before the not-needed share means anything


def counts(state):
    out = {}
    for v in state["nodes"].values():
        out[v["status"]] = out.get(v["status"], 0) + 1
    return out


def cmd_status(a):
    state = load(a.run)
    c = counts(state)
    c["cost_usd"] = round(sum(v.get("cost_total", 0.0) for v in state["nodes"].values()), 2)
    c["double_read"] = sum(1 for v in state["nodes"].values() if v["status"] == "done" and len(v.get("readings") or []) >= 2)
    print(json.dumps(c))
    for k, v in sorted(state["nodes"].items()):
        for h in v.get("hand_settled") or []:
            print("settled by hand: %s %s branch %s reading %s by %s: %s" % (k, v.get("name"), h["branch"], h["reading"], h["by"], h["class"]))


# ---------------------------------------------------------------- new and rerun

def resolve_commit(rev):
    """A remote ref (origin/master, the default) is fetched first: a new run always starts at the latest pushed ledger
    and code, never a stale local copy (the user, 2026-11-10: "Always move to latest ledger before new sweep"). A fetch
    that fails stops the run rather than start it on old data."""
    if rev.startswith(("origin/", "refs/remotes/origin/")):
        branch = rev.split("origin/", 1)[1]
        subprocess.run(["git", "-C", REPO, "-c", "credential.helper=", "-c", "credential.helper=!gh auth git-credential",
                        "fetch", "-q", "origin", branch], check=True)
    return git("rev-parse", rev).decode().strip()


def daolib_head():
    """DAOLib's pushed master (refs/remotes/origin/master), the one Paragon's gate builds with; the checkout's own HEAD
    or local master can lag it. DAOLIB_REV overrides."""
    for rev in filter(None, (os.environ.get("DAOLIB_REV"), "refs/remotes/origin/master", "HEAD")):
        try:
            return git("rev-parse", rev, cwd=DAOLIB).decode().strip()
        except Exception:
            continue
    return None


def cmd_new(a):
    if os.path.exists(os.path.join(a.run, "state.json")):
        sys.exit("%s already holds a run; give the new one a fresh name" % a.run)
    os.makedirs(a.run, exist_ok=True)
    commit, dl = resolve_commit(a.paragon), daolib_head()
    snap = snapshot(a.run, commit, dl)
    readings = {"port": 2, "triage": 1}[a.purpose] if a.readings is None else (
        a.readings if a.readings == "auto" else int(a.readings))
    state = {"commit": commit, "daolib_commit": dl, "snapshot": snap, "purpose": a.purpose, "readings": readings,
             "skip_decided": not a.audit_decided,
             "critical": [hexaddr(x) for x in a.critical.split(",") if x.strip()],
             "stop": [s for s in a.stop.split(",") if s], "roots": [hexaddr(x) for x in a.roots], "nodes": {}}
    for r in state["roots"]:
        state["nodes"][r] = {"status": "queued", "depth": 0, "via": [], "attempts": []}
    save(a.run, state)
    print("new run", a.run, "at", commit[:10], "DAOLib", (dl or "none")[:10], "roots", state["roots"], a.purpose, readings, "readings")


def cmd_sweep(a):
    """A run over a list, not a root's tree: the ledger's rows (or a file's addresses), callees first, no descent."""
    if os.path.exists(os.path.join(a.run, "state.json")):  # a live run's progress is never overwritten (2026-11-10: a
        sys.exit("%s already holds a run; give the new one a fresh name" % a.run)  # porter's from-file reading did)
    os.makedirs(a.run, exist_ok=True)
    commit, dl = resolve_commit(a.paragon), daolib_head()
    snap = snapshot(a.run, commit, dl)
    me = sys.modules[__name__]
    addrs = extras.sweep_set(me, snap, a.state, a.subsystem, a.from_file)
    led = ledger(snap)
    order, deps, ncallers = extras.topological(me, addrs, offline=a.offline)
    issues = extras.issue_named(me, [(k, (led.get(k) or {}).get("name")) for k in addrs], a.issues_json)
    stop = [s for s in a.stop.split(",") if s]
    readings = {"port": 2, "triage": 1}[a.purpose] if a.readings is None else (a.readings if a.readings == "auto" else int(a.readings))
    state = {"commit": commit, "daolib_commit": dl, "snapshot": snap, "purpose": a.purpose, "readings": readings,
             "skip_decided": False, "critical": [], "stop": stop, "roots": [], "no_expand": True,
             "sweep": {"state": a.state, "subsystem": a.subsystem, "from_file": a.from_file, "size": len(addrs)}, "nodes": {}}
    for i, addr in enumerate(order):
        row = led.get(addr) or {}
        node = {"status": "queued", "depth": 0, "via": [], "attempts": [], "subsystem": row.get("subsystem"), "order": i,
                "deps": deps[addr], "name": row.get("name"), "issue": addr in issues, "callers": ncallers.get(addr, 0)}
        pre = ("stopped", "stop-list", "subsystem %s is on the stop list" % row.get("subsystem")) if row.get("subsystem") in stop \
            else name_prescope(row.get("name"))
        if pre:
            node.update(status=pre[0], scope_rule=pre[1], scope_note=pre[2])
        state["nodes"][addr] = node
    save(a.run, state)
    if a.uncited_modules:  # the complement, once per sweep: functions citing no exe address
        extras.cmd_uncited(me, argparse.Namespace(modules=a.uncited_modules, run=a.run, tree=snap))
    print("new sweep", a.run, "at", commit[:10], "DAOLib", (dl or "none")[:10], "%d functions (%d named in open issues)" % (
        len(addrs), len(issues)), a.purpose, readings, "readings; size it first with `plan --sweep` (same filters), then run "
        "with --budget")


def record_read_failed(failed):
    """Keep the functions this read could not reconcile, so `release --fn` knows a reading was tried (pipeline.READ_FAILED)."""
    if not failed:
        return
    import pipeline
    known = pipeline.read_failed()
    known.update({x: time.time() for x in failed})
    tmp = pipeline.READ_FAILED + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(known, f)
    os.replace(tmp, pipeline.READ_FAILED)


def cmd_read(a):
    """The one step a porter takes to read what its port cites: two Sonnet readings of each given function through the
    driver, past the cost checkpoint, into the shared cache (the sweep, the run and the checkpoint review in one). At most
    extras.READ_CAP functions; more is refused before anything is paid, and the other exit is `release --fn`."""
    wanted = sorted({extras.hexaddr(x) for x in a.addrs})
    if len(wanted) > extras.READ_CAP:
        sys.exit("read: %d functions, the cap is %d a call (each costs two readings and nothing else bounds the spend). Read "
                 "the %d the port needs now, or hand each other one back with its reason:\n%s" % (
                     len(wanted), extras.READ_CAP, extras.READ_CAP, "\n".join(extras.read_exits(wanted, a.tag, extras.READ_CAP))))
    todo = [x for x in wanted if not extras.reconciled(extras.reading_at(CACHE, x))]
    for x in sorted(set(wanted) - set(todo)):
        print(x, "already has a reconciled reading")
    if todo:
        run = os.path.join(extras.runs_dir(), "chain-read-%s-%s" % (a.tag or "adhoc", time.strftime("%m%d-%H%M%S")))
        os.makedirs(run, exist_ok=True)
        listing = os.path.join(run, "addresses.txt")
        with open(listing, "w", encoding="utf-8") as f:
            f.write("\n".join(todo) + "\n")
        cmd_sweep(argparse.Namespace(
            run=run, state="ported", subsystem="", from_file=listing, stop="", paragon="origin/master", purpose="port",
            readings=None, offline=False, issues_json=None, uncited_modules=""))
        p = argparse.ArgumentParser()
        run_args(p)
        ra = p.parse_args([])
        ra.run, ra.workers, ra.past_checkpoint = run, min(ra.workers, len(todo)), True  # no budget: the cap bounds the spend
        cmd_run(ra)
    failed = [x for x in todo if not extras.reconciled(extras.reading_at(CACHE, x))]
    record_read_failed(failed)
    if failed:
        print("read: no reconciled reading for %s (see the run's status above)" % " ".join(failed))
        print("  or hand each back, with the reason it cannot be ported without a reading:")
        for x in failed:
            print("    python tools/chain/chain.py release %s --fn %s --reason \"<why>\"" % (a.tag or "<tag>", x))
        sys.exit(1)
    print("read: %d functions now have a reconciled reading" % len(wanted))


def cmd_rerun(a):
    """The same functions asked again at another Paragon commit; the report then diffs it with the first run."""
    old = load(a.run)
    commit, dl = resolve_commit(a.paragon), daolib_head()
    out = a.out or "%s-%s" % (a.run.rstrip("\\/"), commit[:8])
    if os.path.exists(os.path.join(out, "state.json")):
        print("resuming", out)
    else:
        os.makedirs(out, exist_ok=True)
        snap = snapshot(out, commit, dl)
        nodes = {k: {"status": "queued", "depth": v["depth"], "via": v.get("via", []), "attempts": []}
                 for k, v in old["nodes"].items() if v["status"] == "done"}
        save(out, {"commit": commit, "daolib_commit": dl, "snapshot": snap, "purpose": old.get("purpose", "port"),
                   "readings": old.get("readings", 2), "critical": old.get("critical", []), "stop": old["stop"], "roots": old["roots"], "nodes": nodes,
                   "no_expand": True, "previous": os.path.abspath(a.run)})
        print("rerun", out, "at", commit[:10], len(nodes), "functions")
    a.run = out
    cmd_run(a)
    cmd_report(a)


# ---------------------------------------------------------------- outputs

AGREE = {"ported": {"equivalent", "different", "daolib", "shader"}, "replaced": {"equivalent", "different", "daolib", "shader"},
         "not-needed": {"not-needed", "equivalent"}, "read": {"missing", "not-needed", "daolib"},
         "unread": {"missing", "not-needed", "daolib"}}


def diff_ids(addr, answer):
    return [("%s#%d" % (addr, i + 1), d) for i, d in enumerate(answer.get("differences", []))]


def block_of(facts, a):
    """The basic block an instruction is in: two readers citing neighbouring instructions cite one place."""
    if not is_addr(a):
        return a
    v, start = int(a, 16), a
    for b in facts.get("blocks", []):
        if int(b, 16) <= v:
            start = b
        else:
            break
    return start


def compare_runs(prev, cur):
    """Per function: the verdict then and now; differences by basic block: stayed, new, gone."""
    rows = []
    for k, v in sorted(cur["nodes"].items()):
        p = prev["nodes"].get(k)
        if v["status"] != "done" or not p or p["status"] != "done":
            continue
        facts = exe().facts(k)
        old = {block_of(facts, d["vanilla_address"]) for d in p["answer"]["differences"]}
        new = {block_of(facts, d["vanilla_address"]) for d in v["answer"]["differences"]}
        rows.append({"addr": k, "name": v.get("name"), "before": p["answer"]["verdict"], "after": v["answer"]["verdict"],
                     "stayed": [d for d in v["answer"]["differences"] if block_of(facts, d["vanilla_address"]) in old],
                     "new": [d for d in v["answer"]["differences"] if block_of(facts, d["vanilla_address"]) not in old],
                     "gone": [d for d in p["answer"]["differences"] if block_of(facts, d["vanilla_address"]) not in new]})
    return rows


def reading_summary(nodes):
    """The share of the finished functions that were read twice, why, and what each kind cost."""
    done = [v for v in nodes.values() if v["status"] == "done"]
    two = [v for v in done if len(v.get("readings") or []) >= 2]
    one = [v for v in done if len(v.get("readings") or []) < 2]
    why = {}
    for v in two:
        for w in v.get("double_read") or ["(not recorded)"]:
            w = re.sub(r"\d+ instructions, over \d+", "over the opus threshold", re.sub(r"root 0x\w+", "root", w))
            w = re.sub(r"\d+ indirect call site\(s\)", "an indirect call site", w)
            why[w] = why.get(w, 0) + 1
    cost = lambda vs: sum(v.get("cost_total", 0.0) for v in vs)  # noqa: E731
    return ("Readings: %d of %d done functions read twice (%.0f%%), $%.2f (%s per function); %d read once, $%.2f (%s per function). "
            "Why twice: %s." % (len(two), len(done), 100.0 * len(two) / len(done) if done else 0, cost(two),
                                "$%.2f" % (cost(two) / len(two)) if two else "-", len(one), cost(one),
                                "$%.2f" % (cost(one) / len(one)) if one else "-",
                                ", ".join("%s %d" % kv for kv in sorted(why.items())) or "-"))


def measurements(nodes):
    """The numbers each driver iteration is judged by: cost per function, failed, deferred and plumbing shares."""
    read = [v for v in nodes.values() if v.get("cost_total", 0.0) > 0]
    cost = sum(v.get("cost_total", 0.0) for v in read)
    plumb = sum(v.get("cost_total", 0.0) for v in read if rules.is_plumbing(v))
    n = len(nodes) or 1
    count = lambda s: sum(1 for v in nodes.values() if v["status"] == s)  # noqa: E731
    return ("Measurements: %d functions read, $%s per function; failed %d (%.0f%%), deferred %d (%.0f%%); "
            "readings on plumbing $%.2f (%.0f%% of the cost)." % (
                len(read), "%.2f" % (cost / len(read)) if read else "-", count("failed"), 100.0 * count("failed") / n,
                count("deferred"), 100.0 * count("deferred") / n, plumb, 100.0 * plumb / cost if cost else 0))


def blocked_by(nodes):
    """For each node above a failed one (by `via`, to the roots), the failed functions below it."""
    out = {}
    for k, v in nodes.items():
        if v["status"] != "failed" or k in rules.DEFERRED_BY_RULE:
            continue
        seen, todo = set(), [x["parent"] for x in v.get("via") or []]
        while todo:
            x = todo.pop()
            if x in seen or x not in nodes:
                continue
            seen.add(x)
            out.setdefault(x, []).append(k)
            todo += [y["parent"] for y in nodes[x].get("via") or []]
    return out


def cmd_prefetch(a):
    """Fill the facts cache from the ledger (the working tree's dev/exe_ledger.csv): every function of a subsystem of
    rank <= --rank (rules.rank: 0 rules, 1 engine), rules first; file-format readers, stop names and library plumbing
    are skipped as rules.scope skips them. One Ghidra request at a time, so other users of the server are not held up;
    stop it any time, a later one resumes where it stopped (the cache is per address)."""
    rows = []
    with open(os.path.join(REPO, "dev", "exe_ledger.csv"), encoding="utf-8") as f:
        for r in csv.DictReader(f):
            if rules.rank(r["subsystem"]) <= a.rank and not name_prescope(r["name"]):
                rows.append((rules.rank(r["subsystem"]), r["subsystem"], hexaddr(r["gog"]), r["name"]))
    rows.sort()
    todo = [r for r in rows if _cached("facts", r[2]) is None]
    print("%d engine functions, %d cached, %d to fetch" % (len(rows), len(rows) - len(todo), len(todo)), flush=True)
    t0, done, took = time.time(), 0, []
    for rank, sub, addr, name in todo[:a.limit] if a.limit else todo:
        t = time.time()
        try:
            exe().facts(addr)
        except Exception as e:  # a function Ghidra cannot decompile is noted and passed; the agents' path asks again
            print("%s %s: %s" % (addr, name, str(e)[:160]), flush=True)
        dt = time.time() - t
        took.append(dt)
        median = sorted(took)[len(took) // 2]
        # Yield to the server's other users: never more than half its time, and back off while it is busy.
        time.sleep(a.backoff if len(took) > 10 and dt > 3 * median else dt * a.share)
        done += 1
        if done % 100 == 0:
            print("%d of %d, %.1f s each" % (done, len(todo), (time.time() - t0) / done), flush=True)
    print("done: %d fetched in %.0f s" % (done, time.time() - t0), flush=True)


def cmd_usage(a):
    """usage.jsonl summarised: per call the turns, the input split into fresh, cache-written and cache-read, the output."""
    rows = []
    with open(os.path.join(CACHE, "usage.jsonl"), encoding="utf-8") as f:
        for line in f:
            r = json.loads(line)
            if r.get("t", 0) >= time.time() - a.hours * 3600:
                rows.append(r)
    if not rows:
        return print("no calls in the last %g hours" % a.hours)
    tot = {k: sum((r.get("usage") or {}).get(k) or 0 for r in rows) for k in
           ("input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens", "output_tokens")}
    inp = tot["input_tokens"] + tot["cache_creation_input_tokens"] + tot["cache_read_input_tokens"]
    turns = [r.get("turns") or 0 for r in rows]
    cost = sum(r.get("cost") or 0 for r in rows)
    print("%d calls, $%.2f ($%.2f per call), %.1f turns per call (max %d)" % (len(rows), cost, cost / len(rows),
                                                                             sum(turns) / len(rows), max(turns)))
    print("input %d tokens: fresh %.0f%%, cache written %.0f%%, cache read %.0f%%; output %d tokens" % (
        inp, 100.0 * tot["input_tokens"] / (inp or 1), 100.0 * tot["cache_creation_input_tokens"] / (inp or 1),
        100.0 * tot["cache_read_input_tokens"] / (inp or 1), tot["output_tokens"]))
    for r in sorted(rows, key=lambda r: -(r.get("cost") or 0))[:a.top]:
        u = r.get("usage") or {}
        print("  $%.2f %s %s turns %s, prompt %d chars, written %s read %s out %s" % (
            r.get("cost") or 0, r.get("addr"), r.get("model"), r.get("turns"), r.get("prompt_chars", 0),
            u.get("cache_creation_input_tokens"), u.get("cache_read_input_tokens"), u.get("output_tokens")))


def cmd_report(a):
    state = load(a.run)
    nodes = state["nodes"]
    led = ledger(state["snapshot"])
    c = counts(state)
    cost = sum(v.get("cost_total", 0.0) for v in nodes.values())
    out = ["# chain report: roots %s, Paragon %s, DAOLib %s, %s (%s readings)" % (
        ", ".join(state["roots"]), state["commit"][:10], (state.get("daolib_commit") or "none")[:10],
        state.get("purpose", "port"), state.get("readings", 2)), "",
        "Coverage: " + ", ".join("%s %d" % kv for kv in sorted(c.items())) + "; agents' cost $%.2f" % cost, "",
        reading_summary(nodes), "", measurements(nodes), ""]
    done = [(k, v) for k, v in sorted(nodes.items()) if v["status"] == "done"]
    if state.get("previous"):
        prev = load(state["previous"])
        rows = compare_runs(prev, state)
        bad = sum(len(r["stayed"]) + len(r["new"]) for r in rows)
        out += ["## Against the previous run (%s at %s): %s" % (state["previous"], prev["commit"][:10],
                "the port FAILS: %d differences stay or are new" % bad if bad else "every difference is gone"), "",
                "| function | verdict before | after | stayed | new | gone |", "|---|---|---|---|---|---|"]
        for r in rows:
            out.append("| %s %s | %s | %s | %d | %d | %d |" % (r["addr"], r["name"], r["before"], r["after"], len(r["stayed"]),
                                                            len(r["new"]), len(r["gone"])))
        for r in rows:
            for kind in ("stayed", "new"):
                for d in r[kind]:
                    out.append("- %s %s %s: %s (%s)" % (kind.upper(), r["addr"], d["vanilla_address"], d["what"], d["observable"]))
        out.append("")
    diffs = [(i, k, v, d) for k, v in done for i, d in diff_ids(k, v["answer"])]
    kinds = {"behavioural": [], "structural": [], "unclassified": []}
    for x in diffs:
        kinds[x[3].get("kind") if x[3].get("kind") in ("behavioural", "structural") else "unclassified"].append(x)
    out += ["## Differences (%d: %d behavioural, %d structural, %d unclassified)" % (
        len(diffs), len(kinds["behavioural"]), len(kinds["structural"]), len(kinds["unclassified"])), "",
        "Behavioural: a different condition, value, order or effect a player, script or save could see. Structural: data "
        "structure, ownership or plumbing with the same results. Unclassified: answers made before the schema's `kind`."]
    for kind in ("behavioural", "unclassified", "structural"):
        out += ["", "### %s (%d)" % (kind.capitalize(), len(kinds[kind])), "",
                "| id | function | what | observable | vanilla | Paragon | fix |", "|---|---|---|---|---|---|---|"]
        for i, k, v, d in kinds[kind]:
            out.append("| %s | %s | %s | %s | %s %s | %s | %s |" % (i, v.get("name"), d["what"], d["observable"], d["vanilla_address"],
                                                                  d["vanilla"], d["paragon"], d["fix"]))
    sect = lambda title, items: ["", "## %s (%d)" % (title, len(items)), ""] + items  # noqa: E731
    # Missing is not an end state: each one is ported, or ruled out in dev/ledger_notes.csv with the reason (the user,
    # 2026-11-07: "If the Paragon code doesn't exist, better figure out whether it should exist, and port it if it
    # should"). A sweep over ported rows that finds one also means the ledger row is wrong. The list is the next port
    # batch's input, with each function's spec (chain.py spec).
    miss = [(k, v) for k, v in done if v["answer"]["verdict"] == "missing"]
    out += sect("Missing in Paragon: port each, or rule it out in ledger_notes.csv with the reason", [
        "- %s %s%s%s: %s" % (k, v.get("name"), " [%s]" % v["skipped_comparison"] if v.get("skipped_comparison") else "",
                             " [the ledger says ported: its row is wrong]" if (ledger(state["snapshot"]).get(k) or {}).get("state") == "ported" else "",
                             v["answer"]["summary"]) for k, v in miss])
    with open(os.path.join(a.run, "missing.csv"), "w", encoding="utf-8", newline="") as f:
        w = csv.writer(f)
        w.writerow(["gog", "name", "ledger_state", "decision", "note"])
        for k, v in miss:
            w.writerow([k, v.get("name"), (ledger(state["snapshot"]).get(k) or {}).get("state", ""), "", ""])
    out += sect("The #351 prior contradicted (a name or behaviour correction for the address library)", [
        "- %s %s: %s (prior: %s)" % (k, v.get("name"), v["answer"]["prior"]["where"], (priors().get(k) or {}).get("behaviour", "")[:160])
        for k, v in done if (v["answer"].get("prior") or {}).get("verdict") == "disagree"])
    out += sect("Ledger rows wrong (read, not ported; Paragon cites the address)", [
        "- %s %s: %s" % (k, v.get("name"), v["ledger_row_wrong"]) for k, v in sorted(nodes.items()) if v.get("ledger_row_wrong")])
    out += sect("Hand-offs to DAOLib (lib-agent)", ["- %s %s: %s" % (k, v.get("name"), v["answer"]["daolib_handoff"]["core"] or
                                                                    "core lacks it: " + v["answer"]["daolib_handoff"]["lacks"])
                                                    for k, v in done if v["answer"]["verdict"] == "daolib"])
    out += sect("Hand-offs to the shader listings (elgara-agent)", [
        "- %s %s: %s, pass %s (verdict %s)" % (k, v.get("name"), v["answer"]["shader_handoff"]["family"],
                                               v["answer"]["shader_handoff"]["pass"], v["answer"]["verdict"])
        for k, v in done if (v["answer"].get("shader_handoff") or {}).get("family")])
    dis = []
    for k, v in done:
        row = led.get(k)
        if row and row.get("state") in AGREE and v["answer"]["verdict"] not in AGREE[row["state"]]:
            dis.append("- %s %s: chain says %s, ledger says %s (%s)" % (k, v.get("name"), v["answer"]["verdict"], row["state"],
                                                                         (row.get("note") or row.get("decision_note") or "")[:160]))
    out += sect("Verdicts the ledger disagrees with", dis)
    out += sect("Inferred", ["- %s %s: %s [%s] (tried: %s)" % (k, v.get("name"), i["what"], i["address"], i["tried"])
                             for k, v in done for i in v["answer"]["inferred"]])
    out += sect("Indirect sites unresolved", ["- %s %s %s: looked for %s" % (k, v.get("name"), u["site"], u["looked_for"])
                                              for k, v in done for u in v.get("unresolved", [])])
    out += sect("Stopped (subsystem on the stop-list)", ["- %s (%s)%s, needed by %s" % (k, v.get("subsystem"), (" [" + v["scope_note"] + "]") if v.get("scope_note") else "", ", ".join(
        "%s %s" % (x["parent"], x.get("parent_name") or "") for x in v.get("via", []))) for k, v in sorted(nodes.items())
        if v["status"] == "stopped"])
    out += sect("Deferred (the budget left them; a spec above names them)", [
        "- %s %s (%s, depth %s), needed by %s" % (k, v.get("name") or "", v.get("subsystem"), v.get("depth"), ", ".join(
            "%s %s" % (x["parent"], x.get("parent_name") or "") for x in v.get("via", [])))
        for k, v in sorted(nodes.items()) if v["status"] == "deferred"])
    out += sect("Pending (waiting for)", ["- %s %s: %s" % (k, v.get("name"), ", ".join(v["waits_on"])) for k, v in sorted(nodes.items())
                                          if v["status"] == "pending"])
    out += sect("BLOCKERS: failed nodes (their path's port waits)", [
        "- BLOCKER %s %s%s: %s" % (k, v.get("name"), " [UNRESOLVED: a deeper read]" if v.get("person_only") else "", "; ".join(
            "%s: %s / %s" % tuple(d) for d in v["reconcile_now"]) if v.get("reconcile_now") else v.get("error"))
        for k, v in sorted(nodes.items()) if v["status"] == "failed" and k not in rules.DEFERRED_BY_RULE])
    out += sect("Deferred by rule (failed readings that block nothing)", [
        "- %s %s: %s" % (k, nodes[k].get("name"), rules.DEFERRED_BY_RULE[k]) for k in sorted(rules.DEFERRED_BY_RULE)
        if nodes.get(k, {}).get("status") == "failed"])
    out += sect("Blocked paths (a failed function is below)", ["- %s %s: blocked by %s" % (k, nodes[k].get("name"), ", ".join(b))
                                                                for k, b in sorted(blocked_by(nodes).items())])
    out += sect("Unresolved (three readings, no agreement; a deeper read is next)", ["- %s %s: %s" % (k, v.get("name"), v.get("error"))
                                                                for k, v in sorted(nodes.items()) if v.get("person_only")])
    out += sect("Settled by rule (verdicts, operators, immediates, fields found in a callee or on a path, interpretations)", [
        "- %s %s [%s] %s" % (k, v.get("name"), r, t) for k, v in sorted(nodes.items()) for r, t in v.get("settled") or []])
    unc = os.path.join(a.run, "uncited.md")
    if os.path.isfile(unc):
        out += ["", open(unc, encoding="utf-8").read()]
    out += ["", "Effects are prose: two readings that agree on a branch's site and operator but mean different effects pass "
            "the mechanical check. The operand interpretations of branches whose literals match are read, not compared."]
    path = os.path.join(a.run, "report.md")
    with open(path, "w", encoding="utf-8") as f:
        f.write("\n".join(out) + "\n")
    print(path, len(diffs), "differences")


POINT_KEY = re.compile(r"^(branch 0x[0-9A-Fa-f]+|field (?:global|\+) 0x[0-9A-Fa-f]+|verdict|indirect targets at \S+)")


def point_key(label):
    m = POINT_KEY.match(label)
    return m.group(1).upper().replace("0X", "0x") if m else label


HAND_READINGS = "ABC"


def apply_hand_settlements(readings, hand):
    """Copies of the readings with each hand-settled branch (`chain.py settle`) set, in every reading that cites it, to the
    operator, operands and literals of the reading the keeper chose. The branch text is never new: it is one reading's."""
    rs = copy.deepcopy(readings)
    for h in hand or []:
        chosen = rs[HAND_READINGS.index(h["reading"])]
        pick = next((b for b in chosen["branches"] if hexaddr(b["address"]) == h["branch"]), None)
        if pick is None:
            continue
        for r in rs:
            for b in r["branches"] if r else []:
                if hexaddr(b["address"]) == h["branch"]:
                    b["operator"], b["operands"], b["literals"] = pick["operator"], list(pick["operands"]), list(pick.get("literals") or [])
    return rs


def settle_check(node, facts, branch, reading, evidence):
    """(error, record fields). The checks of `settle`: the node is failed and read three times, the reading is one of the
    three, the branch is in the function and cited by the chosen reading, the evidence are instruction addresses of the
    function that include the branch; the evidence lines are taken from the facts."""
    if node["status"] != "failed" or len(node.get("readings") or []) != 3 or None in node["readings"]:
        return "the node is not a failed node with three readings", None
    if reading not in HAND_READINGS:
        return "--reading is A, B or C: one of the existing readings, never new text", None
    dis = rules.parse_dis(facts.get("disassembly"))
    lines = {a: t for a, t in dis}
    try:
        br = int(branch, 16)
        ev = [int(x, 16) for x in evidence]
    except ValueError:
        return "--branch and --evidence are instruction addresses", None
    if br not in lines or not rules.split_ins(lines[br])[0].startswith("J"):
        return "the branch %s is not a jump in this function" % branch, None
    outside = [hexaddr(x) for x in ev if x not in lines]
    if outside:
        return "evidence outside the function: " + ", ".join(outside), None
    if br not in ev:
        return "the evidence must include the branch itself (0x%08X)" % br, None
    chosen = node["readings"][HAND_READINGS.index(reading)]
    if not any(hexaddr(b["address"]) == "0x%08X" % br for b in chosen["branches"]):
        return "reading %s has no branch at 0x%08X" % (reading, br), None
    return None, {"branch": "0x%08X" % br, "reading": reading, "lines": ["%08X: %s" % (x, lines[x]) for x in sorted(set(ev))]}


def cmd_settle(a):
    """Settle by hand one branch the disassembly cannot decide, by choosing one of the node's three readings: the stored
    reading is reconciled as `reconcile` does, and the branch is marked hand-settled (class, who, the evidence lines) in the
    spec, the port file and `status`. Refused, nothing written, when the choice leaves any other disagreement."""
    state = load(a.run)
    k = hexaddr(a.addr)
    node = state["nodes"].get(k)
    if node is None:
        print("%s: not in the run" % k)
        sys.exit(1)
    facts = _cached("facts", k)
    if not facts:
        print("%s: no cached facts" % k)
        sys.exit(1)
    if getattr(a, "verdict", None):
        settle_verdict(a, state, k, node, facts)
        return
    if not (a.branch and a.reading and a.evidence):
        print("settle: --branch, --reading and --evidence settle a branch; --verdict settles a verdict")
        sys.exit(1)
    err, rec = settle_check(node, facts, a.branch, a.reading.upper(), [x for x in a.evidence.split(",") if x.strip()])
    if err:
        print("settle refused: " + err)
        sys.exit(1)
    rec.update(by=a.by, **{"class": a.klass})
    hand = [h for h in node.get("hand_settled") or [] if h["branch"] != rec["branch"]] + [rec]
    rs = apply_hand_settlements(node["readings"], hand)
    pair = lambda x, y: compare_readings((x, {"targets": {}}), (y, {"targets": {}}), facts, line_source(state["snapshot"]))  # noqa: E731
    tries = [pair(rs[0], rs[2]), pair(rs[1], rs[2]), pair(rs[0], rs[1])]
    dis, sa, sb, notes = next((t for t in tries if not t[0]), tries[-1])
    if dis:
        print("settle refused: the choice leaves other disagreements: " + "; ".join("%s: %s / %s" % tuple(d) for d in dis))
        sys.exit(1)
    answer = merge(sa, sb, facts)
    node.update(status="done", answer=answer, hand_settled=hand, settled=notes)
    for f in ("error", "reconcile_now", "person_only"):
        node.pop(f, None)
    src = "settled by hand (%s) at %s" % (a.by, state["commit"][:10])
    put_exe(k, answer, 3, node.get("targets") or {}, node.get("unresolved") or [], ["hand-settled branch " + rec["branch"]], src)
    put_cmp(k, state["snapshot"], answer, candidates(state["snapshot"], k, facts["name"]), src)
    when = {hexaddr(c["address"]): c["reached_when"] for c in answer["callees"] if is_addr(c["address"])}
    for c in facts["callees"]:
        if disposition(c) == "audit":
            add_child(state, c["address"], k, when.get(c["address"], "?"), name=c.get("name"))
    save(a.run, state)
    print("%s %s: branch %s settled to reading %s by %s (%s)" % (k, node.get("name"), rec["branch"], rec["reading"], a.by, a.klass))


# The Paragon-side fields of a reading: what the readers judged of Paragon, not what they read of the exe.
PARAGON_SIDE = ("verdict", "differences", "paragon", "prior")


def settle_verdict(a, state, k, node, facts):
    """The keeper's verdict on a node whose readings disagree only on the Paragon side: every pair is compared again
    with those fields set alike, and if one pair then agrees on the exe, its merge is stored with the keeper's verdict
    and the differences of the readings that gave it. Refused, nothing written, when the readings differ on the exe."""
    readings = node.get("readings") or []
    chosen = [r for r in readings if r.get("verdict") == a.verdict]
    if not chosen:
        print("settle refused: no reading gives the verdict %s" % a.verdict)
        sys.exit(1)
    alike = [dict(r, **{f: chosen[0].get(f) for f in PARAGON_SIDE}) for r in readings]
    pair = lambda x, y: compare_readings((x, {"targets": {}}), (y, {"targets": {}}), facts, line_source(state["snapshot"]))  # noqa: E731
    tries = [pair(alike[i], alike[j]) for i in range(len(alike)) for j in range(i + 1, len(alike))]
    agreed = next((t for t in tries if not t[0]), None)
    if agreed is None:
        dis = tries[0][0] if tries else []
        print("settle refused: the readings differ on the exe, not only on the verdict: "
              + "; ".join("%s: %s / %s" % tuple(d) for d in dis))
        sys.exit(1)
    _, sa, sb, notes = agreed
    answer = merge(sa, sb, facts)
    for f in PARAGON_SIDE:
        answer[f] = chosen[0].get(f)
    node.update(status="done", answer=answer, settled=notes, verdict_settled={"verdict": a.verdict, "by": a.by})
    for f in ("error", "reconcile_now", "person_only"):
        node.pop(f, None)
    src = "verdict settled by hand (%s) at %s" % (a.by, state["commit"][:10])
    put_exe(k, answer, 3, node.get("targets") or {}, node.get("unresolved") or [], ["hand-settled verdict " + a.verdict], src)
    put_cmp(k, state["snapshot"], answer, candidates(state["snapshot"], k, facts["name"]), src)
    save(a.run, state)
    print("%s %s: verdict settled to %s by %s" % (k, node.get("name"), a.verdict, a.by))


def cmd_reconcile(a):
    """The mechanical comparison again on every node's two saved readings (rules.py), with no agent call and no Ghidra: the
    exe's facts come from the cache. Verdicts and failures are updated; a failed node that now agrees is done and queues the
    functions it reaches. state.json is kept once as state.json.pre-reconcile."""
    state = load(a.run)
    path = os.path.join(a.run, "state.json")
    if not os.path.exists(path + ".pre-reconcile"):
        shutil.copyfile(path, path + ".pre-reconcile")
    nodes, led = state["nodes"], ledger(state["snapshot"])
    st = {"nofacts": [], "scoped": {}, "recovered": [], "still": [], "newly_failed": [], "verdict_changed": [], "unchanged": 0,
          "old_points": {}, "dissolved": {}, "residual": {}, "notes": {}, "notes_nodes": {}}
    for k, v in sorted(nodes.items()):
        if v["status"] not in ("done", "failed"):
            continue
        facts = _cached("facts", k)
        if not facts:
            st["nofacts"].append(k)
            continue
        was = v["status"]
        old = [x[0] for x in ((v.get("reconcile") or {}).get("after") or [])] if was == "failed" else []
        if was == "failed":
            sc = rules.scope(facts["name"], facts, v.get("subsystem") or (led.get(k) or {}).get("subsystem"), LIBRARY)
            if sc:
                v.pop("error", None)
                v.update(scoped_fields(facts, sc))
                st["scoped"].setdefault(sc[1], []).append(k)
                for o in old:
                    st["old_points"][o.split()[0]] = st["old_points"].get(o.split()[0], 0) + 1
                    st["dissolved"][sc[1]] = st["dissolved"].get(sc[1], 0) + 1
                continue
        rs = apply_hand_settlements(v.get("readings") or [], v.get("hand_settled"))
        pair = lambda x, y: compare_readings((x, {"targets": {}}), (y, {"targets": {}}), facts, line_source(state["snapshot"]))  # noqa: E731
        if len(rs) == 3 and None not in rs and was == "failed":  # 2 of 3, as the third reading is taken
            tries = [pair(rs[0], rs[2]), pair(rs[1], rs[2]), pair(rs[0], rs[1])]
            dis, sa, sb, notes = next((t for t in tries if not t[0]), tries[-1])
        elif len(rs) != 2 or None in rs:
            continue
        else:
            dis, sa, sb, notes = pair(rs[0], rs[1])
        keys = {point_key(d[0]) for d in dis}
        for o in old:
            c = o.split()[0]
            st["old_points"][c] = st["old_points"].get(c, 0) + 1
            if point_key(o) not in keys:
                st["dissolved"][c] = st["dissolved"].get(c, 0) + 1
        for r in {r for r, _ in notes}:
            st["notes_nodes"][r] = st["notes_nodes"].get(r, 0) + 1
        for r, _ in notes:
            st["notes"][r] = st["notes"].get(r, 0) + 1
        v["settled"] = notes
        if dis:
            v["status"] = "failed"
            v["error"] = ["The two readings still disagree: " + "; ".join("%s: %s / %s" % d for d in dis)]
            v["reconcile_now"] = [list(map(str, d)) for d in dis]
            v.pop("answer", None)
            for d in dis:
                c = rules.dis_class(d)
                st["residual"][c] = st["residual"].get(c, 0) + 1
            (st["still"] if was == "failed" else st["newly_failed"]).append(k)
            continue
        answer = merge(sa, sb, facts)
        if was == "done" and (v.get("answer") or {}).get("verdict") != answer["verdict"]:
            st["verdict_changed"].append((k, v["answer"]["verdict"], answer["verdict"]))
        v["answer"], v["status"] = answer, "done"
        v.pop("error", None)
        v.pop("reconcile_now", None)
        v.pop("person_only", None)
        put_exe(k, answer, len(rs), v.get("targets") or {}, v.get("unresolved") or [], v.get("double_read") or [],
                "reconciled at " + state["commit"][:10])
        put_cmp(k, state["snapshot"], answer, candidates(state["snapshot"], k, facts["name"]), "reconciled at " + state["commit"][:10])
        if was == "failed":
            st["recovered"].append(k)
            when = {hexaddr(c["address"]): c["reached_when"] for c in answer["callees"] if is_addr(c["address"])}
            for c in facts["callees"]:
                if disposition(c) == "audit":
                    add_child(state, c["address"], k, when.get(c["address"], "?"), name=c.get("name"))
        else:
            st["unchanged"] += 1
    save(a.run, state)
    failed_now = sum(1 for v in nodes.values() if v["status"] == "failed")
    out = ["# reconcile %s (no agent calls)" % a.run, "",
           "Failed before: %d; now: %d. Recovered %d (done now; their callees queued), still failed %d, scoped out by name %d, "
           "newly failed %d, verdict changed %d, no cached facts %d." % (
               len(st["recovered"]) + len(st["still"]) + sum(map(len, st["scoped"].values())), failed_now, len(st["recovered"]),
               len(st["still"]), sum(map(len, st["scoped"].values())), len(st["newly_failed"]), len(st["verdict_changed"]),
               len(st["nofacts"])), ""]
    out += ["Scoped out by name: " + (", ".join("%s %d (%s)" % (r, len(ks), " ".join(ks)) for r, ks in st["scoped"].items()) or "none")]
    out += ["Old failure points by class: " + ", ".join("%s %d" % kv for kv in sorted(st["old_points"].items())) +
            "; dissolved: " + ", ".join("%s %d" % kv for kv in sorted(st["dissolved"].items()))]
    out += ["Settlements by the instruction or the disassembly (points, nodes): " + (", ".join(
        "%s %d/%d" % (r, n, st["notes_nodes"][r]) for r, n in sorted(st["notes"].items())) or "none")]
    out += ["Residual points by class: " + (", ".join("%s %d" % kv for kv in sorted(st["residual"].items())) or "none")]
    out += ["Verdict changes: " + (", ".join("%s %s->%s" % t for t in st["verdict_changed"]) or "none")]
    out += ["", "## Still failed"]
    for k in st["still"] + st["newly_failed"]:
        out.append("- %s %s%s: %s" % (k, nodes[k].get("name"), " (NEWLY failed)" if k in st["newly_failed"] else "",
                                      "; ".join("%s: %s / %s" % tuple(d) for d in nodes[k]["reconcile_now"])))
    out += ["", "## Settled (by the instruction)"]
    for k, v in sorted(nodes.items()):
        for r, t in v.get("settled") or []:
            out.append("- %s %s [%s] %s" % (k, v.get("name"), r, t))
    with open(os.path.join(a.run, "reconcile.md"), "w", encoding="utf-8") as f:
        f.write("\n".join(out) + "\n")
    print("\n".join(out[:12]))
    cmd_status(a)


def roots_of(nodes, k, seen=None):
    seen = seen or set()
    if k in seen:
        return set()
    seen.add(k)
    via = nodes[k].get("via") or []
    if not via:
        return {k}
    return set().union(*(roots_of(nodes, v["parent"], seen) for v in via if v["parent"] in nodes))


# A field whose name says it holds a collection (the readers name fields from the exe's use of them).
CONTAINER = re.compile(r"(?i)list|vector|array|\bmap\b|\bset\b|queue|table|pool|begin|_end\b|\bend\b|count|size|capacity|"
                       r"entries|items|slots")


def refuse_unsettled(k, v, spec_path, what):
    """The one gate for the porter's inputs (spec files and porter hand-backs): a node is portable only when its status is
    done and its stored exe reading is reconciled. Otherwise one line is printed, a spec left by an earlier run is removed so
    nobody ports from it, and True is returned. Nodes the run stopped or never reached are quiet: nothing was meant to be read."""
    if v["status"] == "done" and extras.reconciled(get_exe(k)):
        return False
    if spec_path and os.path.exists(spec_path):
        os.remove(spec_path)
    if v["status"] not in ("stopped", "queued"):
        print("%s %s: not reconciled (%s): %s" % (k, v.get("name"), v["status"], what))
    return True


def cmd_spec(a):
    """One markdown per audited function: the porter's brief, from the reading itself."""
    state = load(a.run)
    nodes = state["nodes"]
    led = ledger(state["snapshot"])
    d = os.path.join(a.run, "spec")
    os.makedirs(d, exist_ok=True)
    orders = {}
    if a.root_order:
        for r in state["roots"]:
            p = os.path.join(d, "order-%s.md" % r)
            if not os.path.exists(p):
                with open(p, "w", encoding="utf-8") as f:
                    f.write("## Order of effects from the root %s %s\n\n(paste the order-of-effects table here)\n"
                            % (r, nodes[r].get("name") or ""))
            with open(p, encoding="utf-8") as f:
                orders[r] = f.read()
    n = 0
    blocked = blocked_by(nodes)
    for k, v in sorted(nodes.items()):
        if refuse_unsettled(k, v, os.path.join(d, k + ".md"), "no spec"):
            continue
        ans = v["answer"]
        facts = exe().facts(k)
        disp = {c["address"]: disposition(c) for c in facts["callees"]}
        row = led.get(k) or {}
        o = ["# %s %s" % (k, v.get("name")), ""]
        if k in blocked:
            o += ["**BLOCKED** by failed %s: this path's port waits.  " % ", ".join(blocked[k]), ""]
        o += [
             "Chain %s at Paragon %s; verdict **%s**; ledger: %s %s." % (os.path.basename(a.run.rstrip("\\/")), state["commit"][:10],
                                                                           ans["verdict"], row.get("state", "no row"), row.get("cited_in", "")),
             "", "Called from: " + (", ".join("%s %s" % (c["address"], c["name"]) for c in facts["callers"]) or "nothing in Ghidra"), "",
             "## What it does", "", ans["summary"], "", "## Branches (each one a test)", "", "| at | taken when | operands | condition | effect |",
             "|---|---|---|---|---|"]
        hs = {h["branch"] for h in v.get("hand_settled") or []}
        o += ["| %s%s | %s | %s | %s | %s |" % (b["address"], " (HAND-SETTLED)" if hexaddr(b["address"]) in hs else "", b["operator"],
                                               ", ".join(b["operands"]), b["condition"], b["effect"]) for b in ans["branches"]]
        if v.get("hand_settled"):
            o += ["", "## Hand-settled branches", "",
                  "The disassembly could not decide these; a keeper chose one reading (`chain.py settle`). Build on it knowing that:", ""]
            o += portfiles.hand_settled_text(v["hand_settled"])
        o += ["", "## Fields", "", "| object | offset | name | access |", "|---|---|---|---|"]
        o += ["| %s | %s | %s | %s |" % (f["object"], f["offset"], f["name"], f["access"]) for f in ans["fields"]]
        held = [f for f in ans["fields"] if CONTAINER.search(f["name"])]
        if held:
            o += ["", "## Containers (answer each in the port)", "",
                  "For each: is its order, its duplicates or its growth observable to the game's mechanics, visuals, scripts, saves or "
                  "data (its API: what a mod could rely on)? "
                  "If so, port it exactly. If not, use the Rust structure that fits, and say in the code why the change cannot "
                  "be seen. Never keep the exe's container only because the exe has it.", ""]
            o += ["- %s %s %s (%s)" % (f["object"], f["offset"], f["name"], f["access"]) for f in held]
        o += ["", "## Callees", "", "| callee | script's decision | reached when | what it does here |", "|---|---|---|---|"]
        names = {c["address"]: c["name"] for c in facts["callees"]}
        node_note = lambda c: ("; **%s in this run**" % nodes[hexaddr(c)]["status"].upper()  # noqa: E731
                               if nodes.get(hexaddr(c), {}).get("status") in ("deferred", "failed", "queued") else "")
        o += ["| %s %s | %s%s | %s | %s |" % (c["address"], names.get(hexaddr(c["address"]), ""), disp.get(hexaddr(c["address"])),
                                               node_note(c["address"]), c["reached_when"], c["note"]) for c in ans["callees"]]
        o += ["| %s %s | library | | |" % (c["address"], c["name"]) for c in facts["callees"] if disp[c["address"]] == "library"]
        if v.get("targets"):
            o += ["", "## Indirect calls", ""] + ["- %s reaches %s" % (s, ", ".join(t)) for s, t in sorted(v["targets"].items())]
        if v.get("unresolved"):
            o += [""] + ["- %s unresolved: %s" % (u["site"], u["looked_for"]) for u in v["unresolved"]]
        o += ["", "## Paragon", ""] + ["- %s:%d: %s" % (p["file"], p["line"], p["what"]) for p in ans["paragon"]]
        if ans["verdict"] == "daolib":
            o += ["", "Hand-off to DAOLib: %s" % (ans["daolib_handoff"]["core"] or "core lacks " + ans["daolib_handoff"]["lacks"])]
        sh = ans.get("shader_handoff") or {}
        if sh.get("family"):
            o += ["", "Draw call: shader family %s, pass %s. Judge it against the decompiled listing: %s (tools/shader_hlsl.py "
                  "over the family's fxc /dumpbin from shaders.erf; CLAUDE.md, the shader rule)." % (sh["family"], sh["pass"], ELGARA)]
        o += ["", "## Differences to port", ""]
        o += ["- **%s** at %s: %s. Observable: %s. Vanilla: %s. Paragon: %s. Fix: %s." % (i, d["vanilla_address"], d["what"],
              d["observable"], d["vanilla"], d["paragon"], d["fix"]) for i, d in diff_ids(k, ans)] or ["(none)"]
        if ans["differences"]:
            o += ["", "## Contracts (each one a test through the public API, in crates/<crate>/tests/)", "",
                  "Each difference's observable is a contract of the game (its mechanics, visuals, scripts, saves or data). "
                  "Pin each with an integration test that uses only the public API (core's pub functions and World, script "
                  "commands, a save round trip, a data read), named for this function and citing the instruction; "
                  "`verify` checks it.", ""]
            o += ["- %s %s: %s" % (i, d["vanilla_address"], d["observable"]) for i, d in diff_ids(k, ans)]
        if ans["inferred"]:
            o += ["", "## Inferred", ""] + ["- %s [%s] (tried: %s)" % (i["what"], i["address"], i["tried"]) for i in ans["inferred"]]
        for r in sorted(roots_of(nodes, k)):
            if r in orders:
                o += ["", orders[r].rstrip()]
        # The code itself is stored once, in the facts cache; the porter reads it there (decompile and disassembly; the
        # disassembly wins where they disagree), not a copy pasted here.
        o += ["", "## Code", "", "Decompile and disassembly of %s: %s (keys value.decompile, value.disassembly)." % (
            k, os.path.join(CACHE, "facts", k + ".json"))]
        with open(os.path.join(d, "%s.md" % k), "w", encoding="utf-8") as f:
            f.write("\n".join(o) + "\n")
        n += 1
    print(d, n, "specs")


def cmd_fields(a):
    """Every field the run's answers read or write, by (object, offset): a struct layout, with disagreeing names flagged."""
    state = load(a.run)
    agg = {}
    for k, v in state["nodes"].items():
        if v["status"] != "done":
            continue
        for ans in [v["answer"]] + (v.get("readings") or [])[1:]:
            for f in ans["fields"]:
                key = (f["object"].strip(), hexint(f["offset"]) or 0)
                e = agg.setdefault(key, {"names": {}, "readers": set(), "writers": set()})
                e["names"][f["name"].strip()] = e["names"].get(f["name"].strip(), 0) + 1
                who = "%s %s" % (k, v.get("name") or "")
                if "read" in f["access"]:
                    e["readers"].add(who)
                if "write" in f["access"]:
                    e["writers"].add(who)
    # Names agree when every two share a word: "object id attribute" and "SmartData attribute (object ID)" do;
    # "decay clock" and "pool reference" do not.
    stop = {"the", "of", "and", "for", "this", "ptr", "pointer", "field", "flag", "value", "byte", "int", "dword"}
    words = lambda s: {w for w in re.findall(r"[a-z0-9]{3,}", s.lower()) if w not in stop}  # noqa: E731
    o = ["# Fields read and written in %s" % os.path.basename(a.run.rstrip("\\/")), "",
         "| object | offset | names (count) | names agree | readers | writers |", "|---|---|---|---|---|---|"]
    flagged = 0
    for (obj, off), e in sorted(agg.items(), key=lambda kv: (kv[0][0].lower(), kv[0][1])):
        ws = [words(n) for n in e["names"]]
        agree = all(x & y for i, x in enumerate(ws) for y in ws[i + 1:])
        flagged += not agree
        o.append("| %s | 0x%X | %s | %s | %s | %s |" % (obj, off, "; ".join("%s (%d)" % kv for kv in sorted(e["names"].items())),
                                                       "yes" if agree else "**NO**", "<br>".join(sorted(e["readers"])),
                                                       "<br>".join(sorted(e["writers"]))))
    path = os.path.join(a.run, "fields.md")
    with open(path, "w", encoding="utf-8") as f:
        f.write("\n".join(o) + "\n")
    print(path, len(agg), "fields,", flagged, "with disagreeing names")


def cmd_ledger(a):
    """Each audited function's audit, for tools/coverage.py: gog, id, name, audit, run, commit, DAOLib, differences."""
    state = load(a.run)
    led = ledger(state["snapshot"])
    path = os.path.join(a.run, "audited.csv")
    n = 0
    with open(path, "w", encoding="utf-8", newline="") as f:
        w = csv.writer(f)
        w.writerow(["gog", "id", "name", "audit", "run", "commit", "daolib_commit", "readings", "differences"])
        for k, v in sorted(state["nodes"].items()):
            if v["status"] != "done":
                continue
            w.writerow([k.lower(), (led.get(k) or {}).get("id", ""), v.get("name"), "audited-" + v["answer"]["verdict"],
                        os.path.basename(a.run.rstrip("\\/")), state["commit"], state.get("daolib_commit") or "",
                        len(v.get("readings") or [1]), len(v["answer"]["differences"])])
            n += 1
    print(path, n, "functions")


def cmd_porter(a):
    """The porter's hand-back against the run. Its JSON: {"functions": [{"address", "verdict", "branches", "fields"}],
    "disputes": [{"address", "site", "saw"}]}, branches and fields in the schema's forms. Each function the port changes
    (verdict different or missing; with --patch, every such function an added line cites must be there) is reconciled
    whole against the settled reading, as two readers are: agreement means the port rests on a reading seen three times,
    a disagreement stops the port. A dispute drops its node to failed, so `run --third` reads it again and the paths
    above it are blocked until it is settled."""
    state = load(a.run)
    nodes = state["nodes"]
    with open(a.handback, encoding="utf-8") as f:
        hb = json.load(f)
    src = line_source(state["snapshot"])
    given = {hexaddr(x["address"]): x for x in hb.get("functions") or []}
    changed = {k for k, v in nodes.items() if v["status"] == "done" and (v.get("answer") or {}).get("verdict") in ("different", "missing")}
    bad = 0
    if a.patch:
        added = "\n".join(line[1:] for line in open(a.patch, encoding="utf-8", errors="replace").read().splitlines()
                          if line.startswith("+") and not line.startswith("+++"))
        cited = {k for k in changed if re.search(r"0x0*%x\b" % int(k, 16), added, re.I)}
        for k in sorted(cited - set(given)):
            print("MISSING %s %s: the port changes it (an added line cites it) and the hand-back has no reading of it"
                  % (k, nodes[k].get("name")))
            bad += 1
    for k, x in sorted(given.items()):
        v = nodes.get(k)
        if not v:
            print("NOT-SETTLED %s: the run has no settled reading of it (%s)" % (k, v and v["status"]))
            bad += 1
            continue
        if refuse_unsettled(k, v, None, "no spec"):
            bad += 1
            continue
        facts = _cached("facts", k)
        settled = v["answer"]
        mine = copy.deepcopy(settled)
        for field in ("verdict", "branches", "fields"):
            if field in x:
                mine[field] = x[field]
        if "branches" not in x or "fields" not in x:
            print("INCOMPLETE %s %s: a changed function's reading is reconciled whole (branches and fields)" % (k, v.get("name")))
            bad += 1
            continue
        texts = {hexaddr(b["address"]): (b.get("condition"), b.get("effect")) for b in settled.get("branches") or []}
        copied = [b for b in x["branches"] if is_addr(b.get("address", "")) and texts.get(hexaddr(b["address"])) == (
            b.get("condition"), b.get("effect"))]
        if x["branches"] and len(copied) * 2 > len(x["branches"]):
            bad += 1
            print("COPIED %s %s: %d of %d branches are the settled reading's words; the porter's reading must be its own"
                  % (k, v.get("name"), len(copied), len(x["branches"])))
            continue
        dis = compare_readings((settled, {"targets": {}}), (mine, {"targets": {}}), facts, src)[0]
        if dis:
            bad += 1
            print("DISAGREES %s %s: the port stops until the porter or the settled reading is shown wrong" % (k, v.get("name")))
            for d in dis:
                print("    %s: settled %s / porter %s" % tuple(d))
        else:
            print("AGREES %s %s: read three times" % (k, v.get("name")))
    with LOCK:
        state = load(a.run) if hb.get("disputes") else {"nodes": {}}
        for d in hb.get("disputes") or []:
            k = hexaddr(d["address"])
            n = state["nodes"].get(k)
            if not n:
                print("DISPUTE %s: not in the run" % k)
                bad += 1
                continue
            n["status"] = "failed"
            n["person_only"] = False
            n["error"] = ["disputed by the porter at %s: %s" % (d.get("site"), d.get("saw"))]
            n["reconcile_now"] = [["porter dispute at %s" % d.get("site"), "settled reading", d.get("saw")]]
            n["disputes"] = n.get("disputes", []) + [d]
            print("DISPUTE %s %s at %s: the node is failed; run --third reads it again; the paths above wait" % (
                k, n.get("name"), d.get("site")))
            bad += 1
        if hb.get("disputes"):
            save(a.run, state)
    print("porter check: %s" % ("FAILS (%d)" % bad if bad else "passes"))
    sys.exit(1 if bad else 0)


def test_bodies(text):
    """The text of every #[test] function in a Rust file: the doc comment and attributes just above it, and its body
    to the closing brace. Citations elsewhere (a module comment, a list of what is untested) are not tests."""
    lines = text.splitlines()
    out, i = [], 0
    while i < len(lines):
        if lines[i].strip().startswith("#[test]"):
            j = i
            while j > 0 and lines[j - 1].strip().startswith(("///", "#[", "//")):
                j -= 1
            k, depth, opened = i, 0, False
            while k < len(lines):
                depth += lines[k].count("{") - lines[k].count("}")
                opened = opened or "{" in lines[k]
                k += 1
                if opened and depth <= 0:
                    break
            out.append("\n".join(lines[j:k]))
            i = k
        else:
            i += 1
    return "\n".join(out)


def cmd_verify(a):
    """A patch against the run: each difference's instruction cited on an added line (or left, in the porter's note),
    and each ported function's branches cited by address in its tests."""
    sys.path.insert(0, HERE)
    from lint import files, test_start
    state = load(a.run)
    added, added_tests = [], []
    starts = {}
    for f, n, is_added, text, _, in_test in files(a.patch, all_ext=True):
        if f not in starts:
            starts[f] = test_start(a.tree, f)
        if starts[f] is not None and n >= starts[f]:
            in_test = True
        if is_added:
            (added_tests if in_test else added).append(text)
    code, tests = "\n".join(added), "\n".join(added_tests)
    is_contract = lambda f: re.search(r"(^|/)crates/[^/]+/tests/", f.replace(os.sep, "/")) is not None  # noqa: E731
    contracts = "\n".join(text for f, n, is_added, text, _, _ in files(a.patch, all_ext=True) if is_added and is_contract(f))
    if a.tree:  # the patched tree's tests decide, read whole: only #[test] functions count (test_bodies)
        tests, contracts = "", ""
        for root, _, fs in os.walk(os.path.join(a.tree, "crates")):
            for fn in fs:
                if fn.endswith(".rs"):
                    p = os.path.join(root, fn)
                    with open(p, encoding="utf-8", errors="replace") as fh:
                        text = fh.read()
                    bodies = test_bodies(text)
                    if is_contract(os.path.relpath(p, a.tree)):
                        contracts += "\n" + bodies
                    tests += "\n" + bodies
    note = open(a.note, encoding="utf-8").read() if a.note else ""
    cites = lambda text, addr: re.search(r"0x0*%x\b" % int(addr, 16), text, re.I) is not None  # noqa: E731
    rows, bad, untested = [], 0, []
    batch = None  # the batch's functions: --functions, else the porter's hand-back; without either, every done function
    if a.functions:
        batch = {hexaddr(x) for x in a.functions.split(",")}
    elif a.porter:
        batch = {hexaddr(x["address"]) for x in json.load(open(a.porter, encoding="utf-8")).get("functions") or []}
    for k, v in sorted(state["nodes"].items()):
        if v["status"] != "done" or (batch is not None and k not in batch):
            continue
        for i, d in ([] if a.branches_only else diff_ids(k, v["answer"])):
            m = re.search(r"^.*%s\b\s*[:\-]\s*(\S.{9,})$" % re.escape(i), note, re.M)
            if cites(code, d["vanilla_address"]) and not cites(contracts, d["vanilla_address"]) and not a.no_tests:
                st = "OK, NO CONTRACT TEST (crates/<crate>/tests/ citing it)"
                bad += 1
            elif cites(code, d["vanilla_address"]):
                st = "OK"
            elif m:
                st = "LEFT"
            elif cites(code, k):
                st = "WEAK (only the function's address)"
                bad += 1
            else:
                st = "MISSING"
                bad += 1
            rows.append("%s\t%s\t%s\t%s" % (i, st, d["vanilla_address"], d["what"][:100]))
        if not a.no_tests and (cites(code, k) or a.branches_only):
            left = lambda addr: re.search(r"^\s*0x0*%x\b\s*[:\-]\s*\S.{9,}$" % int(addr, 16), note, re.M | re.I)  # noqa: E731
            miss = [b["address"] for b in v["answer"]["branches"] if not cites(tests, b["address"]) and not left(b["address"])]
            if miss:
                untested.append("%s %s: %d of %d branches untested: %s" % (k, v.get("name"), len(miss), len(v["answer"]["branches"]),
                                                                          ", ".join(miss)))
    print("\n".join(rows))
    print("%d differences, %d failing: not cited on an added line nor left in the note, or with no contract test" % (len(rows), bad))
    if untested:
        print("Branches no test cites by address (the spec's branch table is the test list):")
        print("\n".join("- " + u for u in untested))
    sys.exit(1 if bad or untested else 0)


def audit_rows(path):
    """The hand audit's difference rows: every row of a table with a 'differs' column (or a 'same?' column, the rows
    marked no), as {id, line, text, addrs}. addrs are the exe addresses cited in the row's vanilla column (the
    'Vanilla' or 'step' one), else anywhere in the row."""
    with open(path, encoding="utf-8") as f:
        lines = f.read().splitlines()
    rows, head = [], None
    for n, line in enumerate(lines, 1):
        if not line.lstrip().startswith("|"):
            head = None
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if head is None:
            head = cells if any(re.search(r"differs|same\?", c, re.I) for c in cells) else False
            continue
        if not head or all(re.fullmatch(r":?-{3,}:?", c) for c in cells):
            continue
        if len(cells) != len(head):
            continue
        same = [c for h, c in zip(head, cells) if re.search(r"same\?", h, re.I)]
        if same and not re.match(r"\W*no\b", same[0], re.I):
            continue
        differs = [c for h, c in zip(head, cells) if re.search(r"differs", h, re.I)]
        if differs and re.match(r"\W*(same\b|—|-+\W*$)", differs[0], re.I):
            continue  # a row the audit itself found no difference in
        van = [c for h, c in zip(head, cells) if re.search(r"vanilla|step|exe", h, re.I)]
        addrs = {int(a, 16) for a in ADDR8.findall(van[0])} if van else set()
        addrs = addrs or {int(a, 16) for a in ADDR8.findall(line)}
        first = cells[0] if re.fullmatch(r"[\w.]{1,4}", cells[0]) else ""
        rows.append({"id": first or "row@%d" % n, "line": n, "text": " / ".join(cells[:3])[:200], "addrs": addrs})
    return rows


def cmd_diffaudit(a):
    """A run's differences against a hand audit's table, mechanically: by function (the exe address ranges Ghidra gives
    each function the run read, and the addresses each audit row cites). No agent calls."""
    state = load(a.run)
    nodes = state["nodes"]
    ranges = {}
    for k, v in nodes.items():
        facts = exe().facts(k) if v["status"] in ("done", "failed") else None
        if facts:
            ranges[k] = [(int(lo, 16), int(hi, 16)) for lo, hi in facts["ranges"]]
    where = lambda x: next((k for k, rs in ranges.items() if any(lo <= x <= hi for lo, hi in rs)), None)  # noqa: E731
    items = {}  # function -> what the run found there
    for k, v in nodes.items():
        if v["status"] != "done":
            continue
        ans = v["answer"]
        # (an older run's differences have no vanilla_address or what: the address is the first one its text cites)
        found = ["%s %s (%s)" % (i, (d.get("what") or d.get("vanilla", ""))[:110],
                                 d.get("vanilla_address") or (ADDR8.findall(d.get("vanilla", "")) or ["?"])[0])
                 for i, d in diff_ids(k, ans)]
        if ans["verdict"] == "missing":
            found.append("%s missing: %s" % (k, ans["summary"][:110]))
        if found:
            items[k] = found
    rows = audit_rows(a.audit)
    both, audit_only, matched = [], [], set()
    for r in rows:
        fns = sorted({where(x) for x in r["addrs"]} - {None})
        hit = [f for f in fns if f in items]
        matched.update(hit)
        if hit:
            both.append((r, hit))
        elif fns:
            verdicts = sorted({nodes[f]["answer"]["verdict"] for f in fns if nodes[f]["status"] == "done"})
            audit_only.append((r, "the run read %s and found no difference there (%s)" % (
                ", ".join("%s %s" % (f, nodes[f].get("name")) for f in fns), ", ".join(verdicts) or "failed")))
        elif r["addrs"]:
            audit_only.append((r, "the run has no finished function holding %s" % ", ".join("0x%08X" % x for x in sorted(r["addrs"]))))
        else:
            audit_only.append((r, "the row cites no exe address"))
    run_only = [(k, items[k]) for k in sorted(items) if k not in matched]
    name = os.path.splitext(os.path.basename(a.audit))[0]
    done = sum(1 for v in nodes.values() if v["status"] == "done")
    o = ["# diffaudit: %s against %s" % (os.path.basename(a.run.rstrip("\\/")), os.path.basename(a.audit)), "",
         "Run: roots %s, Paragon %s, %d functions done, %d with differences. Audit: %d difference rows. Matched by function: "
         "a row's vanilla addresses fall in the function's body. Each one-sided item is a flag." % (
             ", ".join(state["roots"]), state["commit"][:10], done, len(items), len(rows)), "",
         "In both: %d audit rows, %d functions. In the audit only: %d rows. In the run only: %d functions." % (
             len(both), len(matched), len(audit_only), len(run_only)), "", "## In both", ""]
    for r, hit in both:
        o.append("- audit %s (line %d) %s" % (r["id"], r["line"], r["text"]))
        for f in hit:
            o.append("  - run %s %s: %s" % (f, nodes[f].get("name"), "; ".join(items[f])))
    o += ["", "## In the audit, not the run (%d)" % len(audit_only), ""]
    o += ["- FLAG audit %s (line %d) %s: %s" % (r["id"], r["line"], r["text"], why) for r, why in audit_only]
    o += ["", "## In the run, not the audit (%d)" % len(run_only), ""]
    o += ["- FLAG run %s %s: %s" % (k, nodes[k].get("name"), "; ".join(f)) for k, f in run_only]
    path = os.path.join(a.run, "diffaudit-%s.md" % name)
    with open(path, "w", encoding="utf-8") as f:
        f.write("\n".join(o) + "\n")
    print(path, "both %d, audit only %d, run only %d" % (len(both), len(audit_only), len(run_only)))


def sweep_args(p):
    p.add_argument("--state", default="ported", help="the ledger states in the work set, comma-separated (default ported)")
    p.add_argument("--subsystem", default="", help="the ledger subsystems in the work set, comma-separated (default all)")
    p.add_argument("--from-file", help="a list of addresses (the first address of each line) instead of the ledger's rows")


def run_args(r):
    r.add_argument("--workers", type=int, default=3)
    r.add_argument("--model", default="sonnet")
    r.add_argument("--big-model", default="sonnet")  # the user: cheaper agents, no Opus escalation
    r.add_argument("--opus-over", type=int, default=150, help="instructions above which a function goes to --big-model")
    r.add_argument("--limit", type=int)
    r.add_argument("--budget", type=float, help="stop starting new functions once the run has spent this many dollars")
    r.add_argument("--retries", type=int, default=3)
    r.add_argument("--max-not-needed", type=float, default=0.25, help="halt for a scope fix when more than this share of the functions read in this run are not-needed")
    r.add_argument("--past-checkpoint", action="store_true", help="a reviewed run goes on past the quarter-budget checkpoint and the scope stop")
    r.add_argument("--readings", choices=("1", "2", "auto"), help="override the run's (port: auto, triage: 1)")
    r.add_argument("--max-turns", type=int, default=80)
    r.add_argument("--retry-failed", action="store_true", help="ask the failed nodes again")
    r.add_argument("--skip-decided", action="store_true", help="from now on stop callees the ledger has decided (not-needed, replaced) unread, and stop the queued ones")
    r.add_argument("--third", action="store_true", help="a third blind reading (big model) of each failed node, given only the residual factual disagreements; done when it agrees completely with one of the first two, else unresolved, for a deeper read")


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    ap = argparse.ArgumentParser()
    sp = ap.add_subparsers(dest="cmd", required=True)
    piped = pipeline.add_commands(sp)
    n = sp.add_parser("new")
    n.add_argument("run")
    n.add_argument("roots", nargs="+")
    n.add_argument("--stop", default=DEFAULT_STOP, help="subsystems not descended into (comma-separated)")
    n.add_argument("--paragon", default="origin/master")
    n.add_argument("--purpose", choices=("port", "triage"), default="port", help="port: two readings (the user's rule of 2026-10-31); triage: one reading")
    n.add_argument("--readings", choices=("1", "2", "auto"), help="the run's readings (default: port 2, triage 1; auto only with the user's go-ahead)")
    n.add_argument("--critical", default="", help="play-critical root addresses, comma-separated: every function under one is read twice")
    n.add_argument("--audit-decided", action="store_true", help="read callees the ledger has decided (not-needed, replaced) too; by default they are stopped unread")
    r = sp.add_parser("run")
    r.add_argument("run")
    run_args(r)
    rr = sp.add_parser("rerun")
    rr.add_argument("run")
    rr.add_argument("--paragon", required=True)
    rr.add_argument("--out")
    run_args(rr)
    for name in ("status", "report", "fields", "ledger", "reconcile"):
        sp.add_parser(name).add_argument("run")
    s = sp.add_parser("spec")
    s.add_argument("run")
    s.add_argument("--root-order", action="store_true", help="include spec/order-<root>.md (a stub, written once) in each spec")
    da = sp.add_parser("diffaudit")
    da.add_argument("run")
    da.add_argument("audit", help="a hand audit's markdown: its difference tables cite exe addresses (0x00XXXXXX)")
    sw = sp.add_parser("sweep")
    sw.add_argument("run")
    sweep_args(sw)
    sw.add_argument("--stop", default="", help="subsystems left out (a sweep names its subsystems with --subsystem; default none)")
    sw.add_argument("--paragon", default="origin/master")
    sw.add_argument("--purpose", choices=("port", "triage"), default="port")
    sw.add_argument("--readings", choices=("1", "2", "auto"))
    sw.add_argument("--offline", action="store_true", help="the facts cache only for the callee order (a function not cached has no callees)")
    sw.add_argument("--issues-json", help="open issues as `gh issue list --json number,title,body` gives them (else gh is called)")
    sw.add_argument("--uncited-modules", default="crates/core/src,crates/paragon/src/scripting",
                    help="modules whose functions citing no exe address are listed in the report (empty: not)")
    rd = sp.add_parser("read", help="read these functions now (two Sonnet readings each, at most %d a call) into the shared cache" % extras.READ_CAP)
    rd.add_argument("addrs", nargs="+", help="exe addresses")
    rd.add_argument("--tag", help="your port tag (names the run folder; the release command in a refusal)")
    un = sp.add_parser("uncited")
    un.add_argument("--modules", default="crates/core/src,crates/paragon/src/scripting", help="comma-separated paths under the tree")
    un.add_argument("--run", help="write <run>/uncited.md, which the run's report includes")
    un.add_argument("--tree", help="the tree to scan (default: this repository)")
    pl = sp.add_parser("plan")
    pl.add_argument("roots", nargs="*")
    sweep_args(pl)
    pl.add_argument("--sweep", action="store_true", help="size a sweep (the ledger's list, no descent) instead of a root's tree")
    pl.add_argument("--stop", default=None, help="subsystems not descended into (default: the tree's list; none for a sweep)")
    pl.add_argument("--paragon", default="origin/master")
    pl.add_argument("--audit-decided", action="store_true")
    pl.add_argument("--offline", action="store_true", help="the facts cache only: a function not cached is counted unfetched")
    pl.add_argument("--write", help="write the one-page run plan here")
    pl.add_argument("--record", help="store the count and estimate in this run's state (shown in RUNS.md)")
    rs = sp.add_parser("readings-stats")
    rs.add_argument("--out")
    se = sp.add_parser("settle")
    se.add_argument("run")
    se.add_argument("addr")
    se.add_argument("--branch", help="the jump's instruction address")
    se.add_argument("--reading", help="A, B or C: one of the node's existing readings")
    se.add_argument("--evidence", help="instruction addresses of the function, comma-separated, including the branch")
    se.add_argument("--verdict", help="instead of a branch: the keeper's verdict, where the readings agree on the exe")
    se.add_argument("--by", required=True, help="who settled it")
    se.add_argument("--class", dest="klass", default="", help="the driver gap it shows, e.g. 'flag setter not adjacent'")
    ru = sp.add_parser("runs")
    ru.add_argument("--out", help="default tools/chain/RUNS.md")
    sp.add_parser("migrate").add_argument("--run", help="a run folder: its settled answers, else every per-commit cache")
    pf = sp.add_parser("prefetch")
    pf.add_argument("--rank", type=int, default=1, help="0: rule subsystems only; 1: and the engine's (default)")
    pf.add_argument("--limit", type=int)
    pf.add_argument("--share", type=float, default=1.0, help="sleep this many times each fetch's own time after it (1: half the server)")
    pf.add_argument("--backoff", type=float, default=30.0, help="seconds to wait when a fetch is 3x slower than the median")
    po = sp.add_parser("porter")
    po.add_argument("run")
    po.add_argument("handback", help="the porter's JSON: functions (address, verdict, branches, fields) and disputes")
    po.add_argument("--patch", help="the port's patch: every changed function an added line cites must be read")
    u = sp.add_parser("usage")
    u.add_argument("--hours", type=float, default=24)
    u.add_argument("--top", type=int, default=10)
    v = sp.add_parser("verify")
    v.add_argument("run")
    v.add_argument("patch")
    v.add_argument("--note", help="the porter's note: lines '<id>: why it was left'")
    v.add_argument("--tree", help="the patched worktree: finds test modules, and counts its tests")
    v.add_argument("--no-tests", action="store_true")
    v.add_argument("--functions", help="the batch: comma-separated addresses (else --porter's, else every done function)")
    v.add_argument("--porter", help="the porter's hand-back JSON: its functions are the batch")
    v.add_argument("--branches-only", action="store_true",
                   help="a follow-up batch of tests: check the batch's branch tests only, not the differences ported earlier")
    a = ap.parse_args()
    if a.cmd in piped:
        return piped[a.cmd](a)
    {"new": cmd_new, "run": cmd_run, "rerun": cmd_rerun, "status": cmd_status, "report": cmd_report, "spec": cmd_spec,
     "fields": cmd_fields, "reconcile": cmd_reconcile, "ledger": cmd_ledger, "verify": cmd_verify, "diffaudit": cmd_diffaudit, "usage": cmd_usage, "porter": cmd_porter, "prefetch": cmd_prefetch, "migrate": cmd_migrate,
     "plan": lambda a: extras.cmd_plan(sys.modules[__name__], a), "readings-stats": lambda a: extras.cmd_readings_stats(sys.modules[__name__], a),
     "sweep": cmd_sweep, "read": cmd_read, "settle": cmd_settle, "uncited": lambda a: extras.cmd_uncited(sys.modules[__name__], a), "runs": lambda a: extras.cmd_runs(sys.modules[__name__], a)}[a.cmd](a)


if __name__ == "__main__":
    main()
