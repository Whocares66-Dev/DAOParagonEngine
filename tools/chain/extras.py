"""chain.py's cost rules, kept apart so two agents running chains use one set: the dry run (`plan`), the #351 prior
(the systematic reading's reconciled finals, fed to a reading as a claim and checked mechanically), the per-address lock
across runs, the second-reading statistics, and the table of runs (RUNS.md). No agent is called from here.

Functions that need chain.py's own (ledger, disposition, the facts cache) take the module as `C`."""
import collections
import csv
import glob
import json
import os
import re
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ADDR = re.compile(r"0x([0-9A-Fa-f]{6,8})\b")
LOCK_STALE = 3600.0


def hexaddr(a):
    return "0x%08X" % int(str(a).strip(), 16)


# ---------------------------------------------------------------- the #351 prior

# What the finals' `kind` column says is plumbing: stopped at enqueue unless the ledger has the function ported or read.
# Constructors, destructors and data are not here: a constructor sets defaults a player can see, and a ctor in a plumbing
# subsystem is already scoped by rules.scope.
PLUMBING_KINDS = ("thunk", "adjustor thunk", "library", "stl", "stub", "not-a-function", "fragment", "chunk")
_PRIOR = {}


def prior_patterns():
    base = os.environ.get("READINGS_DIR", os.environ.get("TEMP", os.environ.get("TMPDIR", "/tmp")))
    lib3 = os.environ.get("DAOLIB_FINALS", r"C:\project\DAOLib-paragon\build\lib-agent-3-names\final")
    return [os.path.join(base, "readings", "*", "final", "*-names.tsv"), os.path.join(base, "lib-agent-final-*.tsv"),
            os.path.join(base, "lib-agent-2-c2", "*-final.tsv"), os.path.join(lib3, "*.tsv")]


def address_ids(path):
    """id -> GOG address, from the address library's gog-1.05 column."""
    out = {}
    if not os.path.isfile(path):
        return out
    with open(path, encoding="utf-8") as f:
        for r in csv.DictReader(f):
            if r.get("gog-1.05"):
                out[r["id"]] = hexaddr(r["gog-1.05"])
    return out


def load_priors(addresses_csv):
    """gog address -> {id, name, kind, behaviour, evidence, signature}, the newest final naming each ID winning."""
    if addresses_csv in _PRIOR:
        return _PRIOR[addresses_csv]
    ids = address_ids(addresses_csv)
    files = sorted((f for p in prior_patterns() for f in glob.glob(p)), key=os.path.getmtime)
    out = {}
    for path in files:
        with open(path, encoding="utf-8", errors="replace") as f:
            for line in f:
                c = line.rstrip("\n").split("\t")
                if len(c) >= 4 and c[0].isdigit() and c[0] in ids and c[1].strip():
                    out[ids[c[0]]] = {"id": c[0], "name": c[1], "kind": c[2], "behaviour": c[3],
                                      "evidence": c[4] if len(c) > 4 else "", "signature": c[5] if len(c) > 5 else ""}
    _PRIOR[addresses_csv] = out
    return out


def prior_text(p):
    """The prompt's section: a claim to confirm or contradict."""
    if not p:
        return "(none: answer prior as `none`)"
    return ("The systematic reading (#351) named this function %s (kind %s) and said: %s\n  Its evidence: %s\n  Its signature: %s\n"
            "This is a CLAIM to confirm or contradict from the disassembly, not a starting point: read the function "
            "yourself. Answer `prior` as agree (the exe bears it out), disagree (say what the exe shows instead, a name or "
            "behaviour correction), with a sentence saying where." % (p["name"], p["kind"], p["behaviour"], p["evidence"] or "-",
                                                                    p["signature"] or "-"))


def prior_errors(addr, facts, answer, p):
    """The prior's evidence addresses the reading does not account for: each outside this function's body, not one of its
    callees, and named nowhere in the answer (callees, sites, branches, fields, prose)."""
    errors = []
    pr = answer.get("prior") or {}
    if pr.get("verdict") not in ("agree", "disagree", "none"):
        errors.append("prior: answer agree, disagree or none, with a sentence saying where.")
    elif p and pr["verdict"] == "none":
        errors.append("prior: the #351 reading exists for this function (shown above); answer agree or disagree.")
    elif not p and pr["verdict"] != "none":
        errors.append("prior: no #351 reading is given for this function; answer none.")
    elif len((pr.get("where") or "").strip()) < 8 and pr["verdict"] != "none":
        errors.append("prior: say where in a sentence.")
    if not p:
        return errors
    text = json.dumps({k: v for k, v in answer.items() if k != "name"}).lower()
    names = {c["address"].lower() for c in facts["callees"]}
    for m in dict.fromkeys(ADDR.findall(p["evidence"])):
        a = hexaddr(m)
        if C_in_body(facts, a) or a.lower() in names or a.lower() in text or ("0x" + m.lower().lstrip("0")) in text:
            continue
        errors.append("The prior cites %s; account for it (a callee, site, field or the exe's disagreement, by address)." % a)
    return errors


def C_in_body(facts, a):
    v = int(a, 16)
    return any(int(lo, 16) <= v <= int(hi, 16) for lo, hi in facts["ranges"])


def kind_prescope(priors, addr, row):
    """(status, rule, note) when the finals call the function plumbing and the ledger has it neither ported nor read."""
    p = priors.get(addr)
    if p and p["kind"] in PLUMBING_KINDS and (row or {}).get("state") not in ("ported", "read"):
        return "stopped", "kind", "the systematic reading's kind is %s" % p["kind"]
    return None


# ---------------------------------------------------------------- the lock per address across runs

def lock_dir(cache):
    d = os.path.join(cache, "locks")
    os.makedirs(d, exist_ok=True)
    return d


def holder_alive(path):
    """Whether the process that took the lock still runs: a killed run's locks are stale at once, not after an hour (on
    2026-11-07 a stopped sweep's 45 locks held four restarted sweeps idle)."""
    try:
        pid = json.load(open(path, encoding="utf-8"))["pid"]
    except Exception:
        return True  # being written: treat as held
    if pid == os.getpid():
        return True
    if os.name == "nt":
        import ctypes
        h = ctypes.windll.kernel32.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
        if not h:
            return False
        code = ctypes.c_ulong()
        ok = ctypes.windll.kernel32.GetExitCodeProcess(h, ctypes.byref(code))
        ctypes.windll.kernel32.CloseHandle(h)
        return bool(ok) and code.value == 259  # STILL_ACTIVE
    try:
        os.kill(pid, 0)
        return True
    except OSError:
        return False


def acquire(cache, addr, run, wait=True, poll=10.0):
    """The address is held by this run on return. True when it was free; False after waiting for another run's hold to end (the
    caller then looks the stored result up, as work_locked does first). A lock older than an hour is stale and taken over."""
    path = os.path.join(lock_dir(cache), addr + ".lock")
    waited = False
    while True:
        try:
            fd = os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY)
            with os.fdopen(fd, "w") as f:
                json.dump({"run": run, "pid": os.getpid(), "t": time.time()}, f)
            return not waited
        except FileExistsError:
            try:
                if time.time() - os.path.getmtime(path) > LOCK_STALE or not holder_alive(path):
                    os.remove(path)
                    continue
            except OSError:
                continue
            if not wait:
                return False
            waited = True
            time.sleep(poll)


def release(cache, addr):
    try:
        os.remove(os.path.join(lock_dir(cache), addr + ".lock"))
    except OSError:
        pass


# ---------------------------------------------------------------- runs

def runs_dir():
    return os.environ.get("CHAIN_RUNS") or os.path.join(os.path.dirname(os.path.dirname(os.path.dirname(HERE))), "scratch")


def run_dirs():
    return sorted(d for d in glob.glob(os.path.join(runs_dir(), "chain-*")) if os.path.isfile(os.path.join(d, "state.json")))


def load_state(d):
    with open(os.path.join(d, "state.json"), encoding="utf-8") as f:
        return json.load(f)


def cost_of(nodes):
    return sum(v.get("cost_total", 0.0) for v in nodes.values())


def verdict_mix(nodes):
    return collections.Counter(v["answer"]["verdict"] for v in nodes.values() if v["status"] == "done" and v.get("answer"))


def cmd_runs(C, a):
    rows, tot = [], collections.Counter()
    tot_cost = 0.0
    for d in run_dirs():
        try:
            s = load_state(d)
        except (OSError, ValueError):
            continue
        nodes = s["nodes"]
        name = os.path.basename(d)
        roots = ", ".join("%s %s" % (r, (nodes.get(r) or {}).get("name") or "") for r in s.get("roots", [])[:4]).strip()
        if s.get("sweep"):
            sw = s["sweep"]
            roots = "sweep of %d rows (state %s%s)" % (sw["size"], sw["state"], ", " + sw["subsystem"] if sw.get("subsystem") else "")
        if len(s.get("roots", [])) > 4:
            roots += " (+%d)" % (len(s["roots"]) - 4)
        scope = "stop %s; ledger gating %s" % (",".join(s["stop"]) if s.get("stop") else "none",
                                                "yes" if s.get("skip_decided") else "no")
        dry = s.get("dry_run")
        dry_s = "%d (est. $%.0f)" % (dry["to_read"], dry["estimate"]) if dry else "-"
        cost = cost_of(nodes)
        done = sum(1 for v in nodes.values() if v["status"] == "done")
        mix = verdict_mix(nodes)
        diffs = sum(len(v["answer"].get("differences") or []) for v in nodes.values() if v["status"] == "done" and v.get("answer"))
        n_diff_fn = sum(1 for v in nodes.values() if v["status"] == "done" and v.get("answer") and v["answer"].get("differences"))
        rows.append("| %s | %s | %s | %s | $%.2f | %d | %s | %d in %d functions |" % (
            name, roots or "-", scope, dry_s, cost, done, ", ".join("%s %d" % kv for kv in sorted(mix.items())) or "-", diffs, n_diff_fn))
        tot.update(runs=1, done=done, diffs=diffs, diff_fns=n_diff_fn)
        tot_cost += cost
    out = ["# Chain runs", "",
           "One row per run (`chain.py runs` regenerates this from the runs' state files under `%s`). Scope: the stop list and "
           "whether the ledger's not-needed and replaced callees are stopped unread. Dry run: the `plan` count of functions to read "
           "and its estimate, where one was recorded. Yield: differences found, by the report's count." % runs_dir().replace("\\", "/"), "",
           "| run | roots | scope | dry run | cost | done | verdict mix | yield |", "|---|---|---|---|---|---|---|---|"] + rows
    out += ["", "Totals: %d runs, $%.2f spent, %d functions done, %d differences in %d functions ($%.2f per difference)." % (
        tot["runs"], tot_cost, tot["done"], tot["diffs"], tot["diff_fns"], tot_cost / tot["diffs"] if tot["diffs"] else 0), ""]
    path = a.out or os.path.join(HERE, "RUNS.md")
    with open(path, "w", encoding="utf-8") as f:
        f.write("\n".join(out))
    print(path, out[-2].strip())


# ---------------------------------------------------------------- measured cost

def measured_costs(C):
    """Cost per function from stored runs: nodes an agent read (cost_total > 0, not served from the cache), by verdict, by the
    ledger state they had, and the recheck and one-reading kinds apart."""
    by_verdict, by_state = collections.defaultdict(list), collections.defaultdict(list)
    recheck, one, full = [], [], []
    seen = set()
    for d in run_dirs():
        try:
            s = load_state(d)
        except (OSError, ValueError):
            continue
        led = C.ledger(s["snapshot"]) if os.path.isdir(s.get("snapshot", "")) else {}
        for k, v in s["nodes"].items():
            c = v.get("cost_total", 0.0)
            if v["status"] != "done" or not v.get("answer") or c <= 0 or v.get("cached") or (d, k) in seen:
                continue
            seen.add((d, k))
            by_verdict[v["answer"]["verdict"]].append(c)
            by_state[(led.get(k) or {}).get("state") or "unread"].append(c)
            (recheck if v.get("recheck") else one if len(v.get("readings") or []) == 1 else full).append(c)
    return {"verdict": by_verdict, "state": by_state, "recheck": recheck, "one": one, "full": full}


def mean(xs, default=0.0):
    return sum(xs) / len(xs) if xs else default


# ---------------------------------------------------------------- the budget

DEFAULT_PER_FUNCTION = 2.0  # dollars: README's measured cost of a function with two readings, until this run has measured its own


class Budget:
    """Every dollar an agent call costs, counted as it is paid (`add`, from the one place calls are made), and the rule for
    starting work: a function starts only when what is spent, plus what the functions in flight are still expected to cost,
    plus this one, stays within the cap. The state file's `cost_total` is written when a node finishes, so a sum over it
    misses the calls a running node has made, the calls that failed and a node's retries that crashed; this counter does not."""

    def __init__(self, cap=None, base=0.0, per_function=DEFAULT_PER_FUNCTION):
        self.cap, self.spent, self.per_function = cap, base, per_function
        self.measured = False  # until a function's cost is known the default is a guess: one function at a time
        self.inflight = {}  # address -> dollars spent on it since it started
        self.lock = threading.Lock()

    def add(self, addr, cost):
        with self.lock:
            self.spent += cost or 0.0
            if addr in self.inflight:
                self.inflight[addr] += cost or 0.0

    def expected(self):
        """What the functions in flight are still expected to cost (the per-function estimate less what each has cost)."""
        return sum(max(self.per_function - v, 0.0) for v in self.inflight.values())

    def projected(self):
        return self.spent + self.expected()

    def would_pass(self, limit=None):
        """True when starting one more function could take the total past the limit (default: the cap)."""
        limit = self.cap if limit is None else limit
        return limit is not None and (self.spent >= limit or self.projected() + self.per_function > limit
                                      or bool(self.inflight and not self.measured))

    def try_start(self, addr, limit=None, force=False):
        """Reserves a start for addr when the limit allows it (atomic with the check); False when it does not. `force`
        starts it whatever the estimate says (a review point's first function)."""
        with self.lock:
            limit = self.cap if limit is None else limit
            if not force and limit is not None and (self.spent >= limit or (self.inflight and not self.measured)
                                                    or self.spent + self.expected() + self.per_function > limit):
                return False
            self.inflight[addr] = 0.0
            return True

    def end(self, addr):
        with self.lock:
            self.inflight.pop(addr, None)

    def measure(self, nodes):
        """The per-function estimate from the nodes of this run that cost something (their own `cost_total`), else the default."""
        costs = [v["cost_total"] for v in nodes.values() if v.get("cost_total", 0.0) > 0]
        self.per_function, self.measured = mean(costs, DEFAULT_PER_FUNCTION), bool(costs)
        return self.per_function


def cost_from_output(text):
    """The dollars a claude call reports in its JSON output, 0 when there is none (a call that died before answering)."""
    try:
        return float(json.loads(text).get("total_cost_usd") or 0)
    except Exception:
        return 0.0


# ---------------------------------------------------------------- the dry run

def plan_snapshot(C, rev):
    commit, dl = C.resolve_commit(rev), C.daolib_head()
    dest = os.path.join(C.CACHE, "plan-snap", "%s-%s" % (commit[:10], (dl or "none")[:10]))
    return C.snapshot(dest, commit, dl), commit, dl


def sweep_set(C, snap, states, subsystems, from_file):
    """The work set of a sweep, from the ledger (rows in the given states and subsystems) or a file's addresses, sorted."""
    if from_file:
        out = set()
        with open(from_file, encoding="utf-8") as f:
            for line in f:
                m = ADDR.search(line)
                if m:
                    out.add(hexaddr(m.group(0)))
        return sorted(out)
    st = {s for s in states.split(",") if s}
    sub = {s for s in subsystems.split(",") if s}
    return sorted(k for k, r in C.ledger(snap).items() if r.get("state") in st and (not sub or r.get("subsystem") in sub))


def scc_order(nodes, edges):
    """The nodes callees-first by strongly connected component (Tarjan, iterative: a component is emitted after every
    component it calls), the members of a component by address. Every walk takes nodes and successors in address order, so the
    result is the same every time."""
    index, low, on, stack, comps, counter = {}, {}, set(), [], [], [0]
    for root in sorted(nodes):
        if root in index:
            continue
        work = [(root, iter(sorted(edges[root])))]
        index[root] = low[root] = counter[0]
        counter[0] += 1
        stack.append(root)
        on.add(root)
        while work:
            node, it = work[-1]
            advanced = False
            for nxt in it:
                if nxt not in index:
                    index[nxt] = low[nxt] = counter[0]
                    counter[0] += 1
                    stack.append(nxt)
                    on.add(nxt)
                    work.append((nxt, iter(sorted(edges[nxt]))))
                    advanced = True
                    break
                if nxt in on:
                    low[node] = min(low[node], index[nxt])
            if advanced:
                continue
            work.pop()
            if work:
                low[work[-1][0]] = min(low[work[-1][0]], low[node])
            if low[node] == index[node]:
                comp = []
                while True:
                    w = stack.pop()
                    on.discard(w)
                    comp.append(w)
                    if w == node:
                        break
                comps.append(sorted(comp))
    order = [n for comp in comps for n in comp]
    pos = {a: i for i, a in enumerate(order)}
    return order, {a: [d for d in sorted(edges[a]) if pos[d] < pos[a]] for a in order}


def topological(C, addrs, offline=False):
    """(addresses callees first, {address: the callees in the set it waits for}, {address: caller count}), from the facts cache's
    callee lists (Ghidra for what is not cached unless offline), ordered by scc_order: inside a cycle, by address."""
    members = set(addrs)
    edges, ncallers = {}, {}
    for a in addrs:
        f = C._cached("facts", a)
        if f is None and not offline:
            try:
                f = C.exe().facts(a)
            except Exception:
                f = None
        out = set()
        for c in (f or {}).get("callees", []):
            if re.match(r"^(0x)?[0-9A-Fa-f]+$", str(c["address"]).strip()):  # an import (ADVAPI32.DLL::RegCloseKey) has no address
                out.add(hexaddr(c["address"]))
        for s in (f or {}).get("indirect", []):
            for k in s.get("known") or []:
                if k[0] == "function":
                    out.add(hexaddr(k[1]))
        edges[a] = sorted((out & members) - {a})
        ncallers[a] = len((f or {}).get("callers", []))
    order, deps = scc_order(members, edges)
    return order, deps, ncallers


def issue_named(C, rows, issues_json=None):
    """The addresses among rows [(address, name)] that an open issue's title or body names, by address or by the full name."""
    import subprocess
    try:
        if issues_json:
            data = json.load(open(issues_json, encoding="utf-8"))
        else:
            p = subprocess.run(["gh", "issue", "list", "-R", "Whocares66-Dev/DAOParagonEngine", "--state", "open", "--limit", "500",
                                "--json", "number,title,body"], capture_output=True, text=True, encoding="utf-8", timeout=120,
                               env=dict(os.environ, GH_PROMPT_DISABLED="1"))
            data = json.loads(p.stdout)
    except Exception as e:
        print("open issues not read (%s): no row is ranked by them" % e, file=sys.stderr)
        return set()
    text = "\n".join("%s\n%s" % (i.get("title"), i.get("body")) for i in data).lower()
    mentioned = {hexaddr(m) for m in ADDR.findall(text)}
    return {a for a, n in rows if a in mentioned or (n and len(n) > 12 and n.lower() in text)}


def cited_by_address(hits, addr):
    """Whether a snapshot line cites the function by its address (candidates()'s hits, which also hold name hits)."""
    pat = re.compile(r"0x0*%x\b" % int(addr, 16), re.I)
    return any(pat.search(h.split(": ", 1)[-1]) for h in hits)


def caller_context(C, addr, facts, limit=10):
    """For each caller with a stored exe reading: the branch it reaches this function from (its reached_when) and its note."""
    out = []
    for c in facts.get("callers", [])[:80]:
        try:
            ex = C.get_exe(hexaddr(c["address"]))
        except ValueError:
            continue
        for e in ((ex or {}).get("exe") or {}).get("callees") or []:
            if C.is_addr(e.get("address", "")) and hexaddr(e["address"]) == addr:
                out.append({"caller": c["address"], "name": c["name"], "reached_when": e["reached_when"], "note": e["note"]})
    return out[:limit]


FN = re.compile(r"^[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?(?:(?:const|async|unsafe|extern \"[^\"]*\")[ \t]+)*fn[ \t]+(\w+)")
EXE_ADDR = re.compile(r"0x00[0-9A-Fa-f]{6}\b")


def rust_fns(text):
    """(name, line, body+doc text) of each fn item with a body, test functions left out. The text is the function's doc comment
    and its body, to the matching brace."""
    lines = text.splitlines()
    out, i = [], 0
    while i < len(lines):
        m = FN.match(lines[i])
        if not m:
            i += 1
            continue
        j = i - 1
        doc, test = [], False
        while j >= 0 and (lines[j].lstrip().startswith(("///", "#[", "//"))):
            s = lines[j].lstrip()
            doc.append(s)
            test = test or s.startswith(("#[test]", "#[cfg(test)]", "#[tokio::test]"))
            j -= 1
        depth, started, k, body = 0, False, i, []
        while k < len(lines):
            body.append(lines[k])
            code = re.sub(r'"(?:[^"\\]|\\.)*"|//.*', "", lines[k])
            for ch in code:
                if ch == "{":
                    depth += 1
                    started = True
                elif ch == "}":
                    depth -= 1
            if (started and depth <= 0) or (not started and code.rstrip().endswith(";")):
                break
            k += 1
        if started and not test:
            out.append((m.group(1), i + 1, "\n".join(doc + body)))
        i = k + 1 if started else i + 1
    return out


def cmd_uncited(C, a):
    """Every fn item in the modules with no exe address (0x00XXXXXX) in its body, its doc comment or its file's module doc, by
    module: the possible inventions."""
    tree = getattr(a, "tree", None) or C.REPO
    mods = [m.strip() for m in a.modules.split(",") if m.strip()]
    files = []
    for m in mods:
        p = os.path.join(tree, m.replace("/", os.sep))
        if os.path.isdir(p):
            for root, dirs, fs in os.walk(p):
                dirs[:] = sorted(d for d in dirs if d not in ("target", "tests"))
                files += [os.path.join(root, f) for f in sorted(fs) if f.endswith(".rs")]
        if os.path.isfile(p + ".rs"):
            files.append(p + ".rs")
        elif os.path.isfile(p):
            files.append(p)
    out, total, uncited = [], 0, 0
    for path in sorted(set(files)):
        text = open(path, encoding="utf-8", errors="replace").read()
        module_doc = "\n".join(l for l in text.splitlines() if l.lstrip().startswith("//!"))
        has_module = bool(EXE_ADDR.search(module_doc))
        fns = rust_fns(text)
        total += len(fns)
        bad = [(n, ln) for n, ln, body in fns if not has_module and not EXE_ADDR.search(body)]
        uncited += len(bad)
        if bad:
            out.append("- %s (%d of %d functions): %s" % (os.path.relpath(path, tree).replace(os.sep, "/"), len(bad), len(fns),
                                                         ", ".join("%s:%d" % b for b in bad)))
    text = ["## Possible inventions: functions citing no exe address (%d of %d in %s)" % (uncited, total, ", ".join(mods)), "",
            "A function whose body, doc comment and file's module doc hold no 0x00XXXXXX address. A helper may be fine; a rule is "
            "not. By module:", ""] + out
    body = "\n".join(text) + "\n"
    if getattr(a, "run", None):
        with open(os.path.join(a.run, "uncited.md"), "w", encoding="utf-8") as f:
            f.write(body)
        print(os.path.join(a.run, "uncited.md"), uncited, "of", total)
    else:
        print(body)


def cmd_plan(C, a):
    sweep = a.sweep
    if a.stop is None:
        a.stop = "" if sweep else C.DEFAULT_STOP
    if not sweep and not a.roots:
        sys.exit("plan: give roots, or --sweep")
    snap, commit, dl = plan_snapshot(C, a.paragon)
    led = C.ledger(snap)
    priors = load_priors(os.path.join(os.path.dirname(os.path.dirname(C.ADDRLIB)), "data", "addresses.csv"))
    stop = [s for s in a.stop.split(",") if s]
    state = {"snapshot": snap, "skip_decided": not a.audit_decided, "stop": stop}
    roots = sweep_set(C, snap, a.state, a.subsystem, a.from_file) if sweep else [hexaddr(r) for r in a.roots]
    nodes, order = {}, collections.deque()
    unfetched = []

    def facts_of(addr):
        f = C._cached("facts", addr)
        if f is None and not a.offline:
            try:
                f = C.exe().facts(addr)
            except Exception:
                f = None
        return f

    def enqueue(addr, name, depth, forced=False):
        if addr in nodes:
            return
        row = led.get(addr) or {}
        sub = row.get("subsystem")
        n = {"depth": depth, "subsystem": sub, "ledger": row.get("state") or "unread", "name": name, "class": None}
        if not forced and depth > 0:
            if sub in stop:
                n["class"] = "stopped: stop list"
            else:
                pre = C.name_prescope(name) or C.ledger_prescope(state, addr) or kind_prescope(priors, addr, row)
                if pre:
                    n["class"] = "stopped: " + pre[1]
        nodes[addr] = n
        if not n["class"]:
            order.append(addr)

    for r in roots:
        if sweep:  # the stop list and the name rules apply to a sweep's members as to a tree's callees
            enqueue(r, (led.get(r) or {}).get("name"), 1)
        else:
            enqueue(r, None, 0, forced=True)
    while order:
        addr = order.popleft()
        n = nodes[addr]
        f = facts_of(addr)
        if f is None:
            n["class"] = "unfetched"
            unfetched.append(addr)
            continue
        n["name"] = f["name"]
        n["instructions"] = f["instructions"]
        sc = C.rules.scope(f["name"], f, n["subsystem"], C.LIBRARY)
        if sc:
            n["class"] = "scoped: " + sc[1]
            continue
        for c in () if sweep else f["callees"]:
            if C.disposition(c) == "audit":
                enqueue(c["address"], c.get("name"), n["depth"] + 1)
        for s in () if sweep else f["indirect"]:
            known = s.get("known") or []
            if known and all(k[0] in ("function", "external") for k in known):
                for k in known:
                    if k[0] == "function":
                        enqueue(hexaddr(k[1]), None, n["depth"] + 1)
        hits = C.candidates(snap, addr, f["name"])
        n["hits"] = len(hits)
        ex = C.get_exe(addr)
        n["exe"] = ex["readings"] if ex else 0
        n["cmp"] = bool(ex) and C.get_cmp(addr, snap, hits) is not None
        if n["ledger"] == "read" and not C.extras.cited_by_address(hits, addr):
            n["class"] = "free: ledger read (missing)" if ex else "read for spec (one reading)"
        elif ex and n["cmp"]:
            n["class"] = "free: stored reading and comparison"
        elif ex and not hits:
            n["class"] = "free: stored reading, no Paragon candidate (missing)"
        elif ex:
            n["class"] = "recheck: stored reading, comparison stale"
        else:
            n["class"] = "read"
    cost = measured_costs(C)
    m_full, m_one, m_re = mean(cost["full"], 1.0), mean(cost["one"], mean(cost["full"], 1.0) / 2), mean(cost["recheck"], 0.15)
    by_state_mean = {k: mean(v, m_full) for k, v in cost["state"].items()}
    est = 0.0
    classes = collections.Counter(n["class"] for n in nodes.values())
    for n in nodes.values():
        if n["class"] == "read":
            est += by_state_mean.get(n["ledger"], m_full)
        elif n["class"] == "read for spec (one reading)":
            est += m_one
        elif n["class"] and n["class"].startswith("recheck"):
            est += m_re
    to_read = classes["read"] + classes["read for spec (one reading)"]
    what = "the sweep of %d ledger rows (state %s%s)" % (len(roots), a.state, ", subsystems " + a.subsystem if a.subsystem else "") \
        if sweep else ", ".join(roots)
    out = ["Dry run from %s at Paragon %s, DAOLib %s; stop list %s; ledger gating %s; no agent called." % (
        what, commit[:10], (dl or "none")[:10], ",".join(stop) or "none", "yes" if state["skip_decided"] else "no"), "",
        "Reachable nodes: %d (%d to read, %d rechecks, %d unfetched: Ghidra or the facts cache had none)." % (
            len(nodes), to_read, sum(v for k, v in classes.items() if k and k.startswith("recheck")), len(unfetched)), "",
        "By class:"] + ["  %5d  %s" % (v, k) for k, v in sorted(classes.items(), key=lambda x: -x[1])]
    subs = collections.defaultdict(collections.Counter)
    for n in nodes.values():
        subs[n["subsystem"] or "(no row)"][n["class"]] += 1
    out += ["", "By subsystem (all / to read):"]
    for s, c in sorted(subs.items(), key=lambda x: -sum(x[1].values())):
        out.append("  %-14s %5d / %d" % (s, sum(c.values()), c["read"] + c["read for spec (one reading)"]))
    states = collections.Counter(n["ledger"] for n in nodes.values())
    out += ["", "By ledger state: " + ", ".join("%s %d" % kv for kv in sorted(states.items())),
            "  of the nodes to read: " + ", ".join("%s %d" % kv for kv in sorted(collections.Counter(
                n["ledger"] for n in nodes.values() if n["class"] == "read").items())),
            "Already stored (cost nothing): %d with an exe reading, %d with a still-valid comparison." % (
                sum(1 for n in nodes.values() if n.get("exe")), sum(1 for n in nodes.values() if n.get("cmp"))), "",
            "Measured cost per function, from %d stored reads: by verdict " % sum(len(v) for v in cost["verdict"].values())
            + ", ".join("%s $%.2f (n=%d)" % (k, mean(v), len(v)) for k, v in sorted(cost["verdict"].items())) + "; by ledger state "
            + ", ".join("%s $%.2f (n=%d)" % (k, mean(v), len(v)) for k, v in sorted(cost["state"].items()))
            + "; one reading $%.2f (n=%d); recheck $%.2f (n=%d)." % (m_one, len(cost["one"]), m_re, len(cost["recheck"])),
            "Estimate: %d functions still to read x the measured cost per ledger state = $%.0f (a checkpoint at $%.0f)." % (
                to_read, est, est / 4)]
    text = "\n".join(out)
    print(text)
    if a.record:
        s = load_run(a.record)
        s["dry_run"] = {"to_read": to_read, "estimate": round(est, 2), "nodes": len(nodes), "at": time.strftime("%Y-%m-%d")}
        C.save(a.record, s)
    if a.write:
        write_plan(a.write, C, roots, nodes, classes, to_read, est, stop, state, commit, sweep)


def load_run(run):
    return load_state(run)


def write_plan(path, C, roots, nodes, classes, to_read, est, stop, state, commit, sweep=False):
    cap = max(5, int(est * 1.25 / 5 + 1) * 5)
    names = ("- a sweep of %d ledger rows (callees first, no descent): play rank <fill in: what a player meets, 1 = most>" % len(roots)
             if sweep else "\n".join("- %s %s: play rank <fill in: what a player meets, 1 = most>" % (r, nodes[r].get("name") or "")
                                      for r in roots))
    text = """# Run plan: <run name>

Fill in every `<...>` before the run starts; the run is not started on an unfilled plan.

## Roots and their play rank
%s

## Scope rules in force
- Stop list (subsystems not descended into): %s.
- Name rules (rules.py): DAOLib file-format readers, stop names, library plumbing, maths, constructors and destructors in plumbing subsystems.
- Kind rule: the systematic reading's kind (thunk, adjustor thunk, library, stl, stub, not-a-function, fragment, chunk) stops a callee unless the ledger has it ported or read.
- Ledger gating: %s (a callee the ledger has not-needed or replaced is stopped unread).
- Read-but-not-ported rows (ledger `read`): verdict missing from the ledger, no comparison; one reading for the spec only if none is stored.
- No Paragon candidate (the script's grep finds no file citing the function): verdict missing, no comparison agent.
- The #351 prior is given to each reading as a claim, its evidence addresses checked.
- Scope changes since this plan: <none | what, and why>

## Dry run (`chain.py plan`, Paragon %s)
- Reachable nodes: %d; to read: %d; rechecks: %d; free (stored or decided by the script): %d.
- Estimated cost: $%.0f (measured cost per function, per ledger state).

## Budget cap and checkpoint
- Budget cap (`--budget`): $%d (the estimate with a quarter over, rounded up). Checkpoint: $%.0f, a quarter of it: `run` halts there and prints the verdict mix; `--past-checkpoint` only after the mix is reviewed.
- Scope stop: the not-needed share of the nodes read in this run above `--max-not-needed` (0.25) halts it for a scope fix.
- Reviewed by: <who>, on <date>.

## What the output is for
- Port: <which port it feeds>
- Issue: <which issue the report is filed on>
- Measurement: <what is measured to say the run paid: differences found per $ against RUNS.md's totals, which verdicts are acted on>
""" % (names, ",".join(stop) or "none", "yes" if state["skip_decided"] else "no", commit[:10], len(nodes), to_read,
       sum(v for k, v in classes.items() if k and k.startswith("recheck")),
       sum(v for k, v in classes.items() if k and (k.startswith("free") or k.startswith("scoped") or k.startswith("stopped"))),
       est, cap, cap / 4)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)
    print("wrote", path)


# ---------------------------------------------------------------- readings-stats

def bucket(n):
    return "<=40" if n <= 40 else "41-150" if n <= 150 else "151-400" if n <= 400 else ">400"


PURPOSE_POINTS = ("verdict", "indirect targets")  # what the function is for: its verdict, who it calls
BRANCH_POINTS = ("branch", "field")               # how it does it: operator, polarity, operands, field, access


def point_level(label):
    label = str(label)
    if label.startswith(PURPOSE_POINTS):
        return "purpose"
    return "branch" if label.startswith(BRANCH_POINTS) else "other"


def cmd_readings_stats(C, a):
    recs = {}
    exe_two = 0
    exe_dir = os.path.join(C.CACHE, "exe")
    for p in glob.glob(os.path.join(exe_dir, "*.json")):
        try:
            if json.load(open(p, encoding="utf-8")).get("readings", 1) >= 2:
                exe_two += 1
        except (OSError, ValueError):
            pass
    for d in run_dirs():
        try:
            s = load_state(d)
        except (OSError, ValueError):
            continue
        for k, v in s["nodes"].items():
            rs = [r for r in v.get("readings") or [] if r]
            if v["status"] not in ("done", "failed") or v.get("cached") or len(rs) < 2:
                continue
            first = (v.get("reconcile") or {}).get("first") or []
            old = recs.get(k)
            if old is None or (first and not old["first"]):
                ans = v.get("answer") or rs[0]
                recs[k] = {"first": first, "verdict": ans.get("verdict"), "run": os.path.basename(d)}
    for k, r in recs.items():
        f = C._cached("facts", k) or {}
        r["ins"] = bucket(f.get("instructions", 0)) if f else "?"
        r["ind"] = "none" if f and not f.get("indirect") else "1+" if f else "?"
        r["purpose"] = any(point_level(x[0]) == "purpose" for x in r["first"])
        r["branch"] = any(point_level(x[0]) == "branch" for x in r["first"])
        r["any"] = bool(r["first"])
    out = ["Second-reading statistics: %d functions with two readings whose first-pair disagreement is recorded in a run (%d exe records have two readings; "
           "the rest were read in runs that did not keep the readings)." % (len(recs), exe_two), "",
           "A disagreement is a point where the two blind readings differed before reconciliation; purpose-level = verdict or an indirect "
           "call's targets (what the function is and who it calls), branch-level = a branch's operator, polarity, literals or operands, or a "
           "field's offset or access. Callee disposition and name are decided by the script, not read, so they cannot differ.", ""]

    def table(title, keyf):
        groups = collections.defaultdict(list)
        for r in recs.values():
            groups[keyf(r)].append(r)
        out.append(title)
        out.append("  %-34s %5s %9s %9s %9s" % ("class", "n", "any", "purpose", "branch"))
        for k, g in sorted(groups.items(), key=lambda x: str(x[0])):
            n = len(g)
            pct = lambda f: "%d (%2.0f%%)" % (sum(1 for r in g if r[f]), 100.0 * sum(1 for r in g if r[f]) / n)  # noqa: E731
            out.append("  %-34s %5d %9s %9s %9s" % (k, n, pct("any"), pct("purpose"), pct("branch")))
        out.append("")
    table("All", lambda r: "all")
    table("By instruction count", lambda r: r["ins"])
    table("By indirect sites", lambda r: r["ind"])
    table("By final verdict", lambda r: r["verdict"])
    table("By instruction count, indirect sites, verdict", lambda r: "%s / %s / %s" % (r["ins"], r["ind"], r["verdict"]))
    text = "\n".join(out)
    print(text)
    if a.out:
        with open(a.out, "w", encoding="utf-8") as f:
            f.write(text)


# ---------------------------------------------------------------- a reading settled enough to port from

def reconciled(r):
    """A stored exe reading (exe/<addr>.json) is reconciled when two readers agreed on it (readings >= 2), or it is the
    driver's own single-reading class (readings == 1, no double_read: a small straight-line function). A function read once
    for a future port's spec carries a double_read note and is not."""
    if not r:
        return False
    if r.get("readings", 0) >= 2:
        return True
    return r.get("readings") == 1 and not r.get("double_read")


def reading_at(cache, addr):
    """The stored exe reading of a function under `cache`, or None."""
    p = os.path.join(cache, "exe", addr + ".json")
    if not os.path.isfile(p):
        return None
    try:
        with open(p, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return None


# ---------------------------------------------------------------- the two exits from an unread function

# The most functions one `chain.py read` takes: it pays two Sonnet readings for each, past the cost checkpoint, with no
# budget to stop it, so the cap is the bound on what one call can spend. A handful is what one port cites that is unread;
# more is a sweep's size (`chain.py plan`, `sweep`, `run --budget`), reviewed at its checkpoint.
READ_CAP = 5


def read_exits(missing, tag=None, cap=READ_CAP):
    """The two ways out of a cited function with no reconciled reading, as exact commands for these addresses: read them
    (the first `cap` in one call), or hand each back with `release --fn` and a reason. The lines the readings check prints."""
    tag = tag or "<tag>"
    out = []
    if missing:
        out.append("  read them now (two Sonnet readings each, up to %d a call): python tools/chain/chain.py read %s"
                   % (cap, " ".join(missing[:cap])))
        if len(missing) > cap:
            out.append("    (%d more: run it again for %s)" % (len(missing) - cap, " ".join(missing[cap:])))
        out.append("  or hand one back, with the reason it cannot be ported without a reading:")
        out += ["    python tools/chain/chain.py release %s --fn %s --reason \"<why>\"" % (tag, a) for a in missing]
    return out
