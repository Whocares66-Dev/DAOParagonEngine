"""The port pipeline's chain.py commands: open, calls, notes, inferences, confirm (.claude/skills/port-pipeline/SKILL.md).

A sweep's difference is in one of four states:
- open: to port, or to leave with a reason;
- claimed: in the claims file, a porter has it;
- ported: its exe instruction is cited on a non-test line added to crates/ since the sweep's commit (a claim, until
  confirmed);
- left: dev/ledger_notes.csv has a `left` row for its instruction, or for its whole function;
- confirmed: `confirm` compared the function again at a later master and the difference is gone.
"""
import csv
import io
import json
import os
import re
import subprocess
import sys

import check_readings as cr
import portfiles

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.environ.get("PARAGON_REPO") or os.path.dirname(os.path.dirname(HERE))
CLAIMS = os.environ.get("CHAIN_CLAIMS", r"C:\project\scratch-tools\sweep-claims.md")
CACHE = os.environ.get("CHAIN_CACHE") or os.path.join(os.environ.get("LOCALAPPDATA", ""), "paragon-chain")
FACTS = os.path.join(CACHE, "facts")
# The functions a `chain.py read` tried and could not reconcile, with when: the one state in which "it needs a reading"
# is true once the porter has tried.
READ_FAILED = os.path.join(CACHE, "read_failed.json")
ADDRESS = re.compile(r"0x[0-9A-Fa-f]{6,8}")
# A filed issue of the repository: the other exit, for a difference that is a feature of its own (a live detail change,
# a dependency graph), not a porter's batch.
ISSUE = re.compile(r"(?<![0-9A-Za-z])#[0-9]{2,5}\b")


def git(*a):
    return subprocess.run(["git", "-C", REPO, *a], capture_output=True, check=True).stdout.decode("utf-8", "replace")


def fetch():
    subprocess.run(["git", "-C", REPO, "-c", "credential.helper=", "-c", "credential.helper=!gh auth git-credential",
                    "fetch", "-q", "origin", "master"], check=True)


def hexa(v):
    return "0x%08X" % v


def instruction(d):
    try:
        return int(str(d.get("vanilla_address", "")).split()[0], 16)
    except (ValueError, IndexError):
        return None


def load_state(run):
    with open(os.path.join(run, "state.json"), encoding="utf-8") as f:
        return json.load(f)


def confirmed_of(run):
    p = os.path.join(run, "confirmed.json")
    return json.load(open(p, encoding="utf-8")) if os.path.exists(p) else {}


def code_citations(added, files):
    """The exe addresses cited on added lines of code: `added` is (path, 1-based line, text) and `files` path -> its
    lines. A line in a test file, or inside a #[test] or #[cfg(test)] item of a source file, ports nothing."""
    s = set()
    tests = {p: cr.test_lines(ls) for p, ls in files.items()}
    for path, n, line in added:
        if path.endswith(".rs") and not cr.is_test_path(path) and n - 1 not in tests.get(path, ()):
            s |= {int(x, 16) for x in cr.addrs_in(line)}
    return s


def states(run):
    """id -> (state, why) for each behavioural difference of the run, against origin/master (fetched).

    A difference counts as ported by a citation added after the commit it was found at: the sweep's, or for a reopened
    one (still there when confirmed) the confirm's, or for one a port introduced (new at a confirm) that confirm's."""
    fetch()
    state = load_state(run)
    cited_since = {}

    def cited(commit):
        if commit not in cited_since:
            added = cr.added_lines(REPO, commit, "origin/master", ["crates"])
            paths = {a[0] for a in added if a[0].endswith(".rs")}
            cited_since[commit] = code_citations(added, cr.read_files(REPO, "origin/master", paths))
        return cited_since[commit]

    left = {}
    for r in csv.DictReader(io.StringIO(git("show", "origin/master:dev/ledger_notes.csv"))):
        if r["decision"] == "left":
            left[int(r["gog"], 16)] = r["note"]
    claimed = {int(f, 16) for f in queue_load()}
    if os.path.exists(CLAIMS):  # the old hand-written claims, until they drain
        for line in open(CLAIMS, encoding="utf-8"):
            m = re.match(r"\s*(0x[0-9A-Fa-f]{6,8})\b", line)
            if m:
                claimed.add(int(m.group(1), 16))
    confirmed = confirmed_of(run)
    reopened = {}
    p = os.path.join(run, "reopened.txt")
    if os.path.exists(p):
        for line in open(p, encoding="utf-8"):
            if "\t" in line:
                i, c = line.split()[:2]
                reopened[i] = c
    found = []  # (id, function, difference, the commit it was found at)
    for addr, v in sorted(state["nodes"].items()):
        a = v.get("answer") or {}
        if v.get("status") != "done" or not a:
            continue
        for n, d in enumerate(a.get("differences") or [], 1):
            if d.get("kind") != "structural":
                i = "%s#%d" % (addr, n)
                found.append((i, addr, d, reopened.get(i, state["commit"])))
    for i, (addr, d, c) in sorted(new_diffs_of(run).items()):
        found.append((i, addr, d, c))
    out = {}
    for i, addr, d, since in found:
        f, ins = int(addr, 16), instruction(d)
        if i in confirmed:
            out[i] = ("confirmed", confirmed[i])
        elif ins is not None and ins in left:
            out[i] = ("left", "row at %s" % hexa(ins))
        elif f in left:
            out[i] = ("left", "function row")
        elif ins is not None and ins != f and ins in cited(since):
            out[i] = ("ported", "cites %s" % hexa(ins))
        elif f in claimed:
            out[i] = ("claimed", "")
        else:
            why = "whole function: port it, or leave it" if ins == f else ""
            if i in reopened:
                why = "still different at %s" % reopened[i]
            elif "#c" in i:
                why = "new at %s: %s" % (since[:10], d.get("what", ""))
            out[i] = ("open", why)
    return state, out


def new_diffs_of(run):
    """The differences a confirm found that the sweep had not: id (<function>#c<n>) -> (function, difference, commit)."""
    p = os.path.join(run, "new_diffs.json")
    if not os.path.exists(p):
        return {}
    return {i: (v["function"], v["difference"], v["commit"]) for i, v in json.load(open(p, encoding="utf-8")).items()}


def cmd_open(a):
    state, st = states(a.run)
    with open(os.path.join(a.run, "open_diffs.txt"), "w", encoding="utf-8") as f:
        f.write("".join("%s\t%s\n" % (i, why) for i, (s, why) in sorted(st.items()) if s == "open"))
    counts = {}
    for s, _ in st.values():
        counts[s] = counts.get(s, 0) + 1
    nodes = state["nodes"]
    missing = [k for k, v in nodes.items() if v.get("status") == "done" and (v.get("answer") or {}).get("verdict") == "missing"]
    failed = [k for k, v in nodes.items() if v.get("status") == "failed"]
    print("%s: %s; open ids in open_diffs.txt" % (os.path.basename(a.run.rstrip("\\/")),
                                                 ", ".join("%s %d" % kv for kv in sorted(counts.items()))))
    print("  missing in Paragon (port, or a not-needed row): %d; failed readings (run --retry-failed, then a third): %d"
          % (len(missing), len(failed)))
    wait = needs_reading(os.path.basename(a.run.rstrip("\\/")))
    if wait:
        print("  needs reading (handed back by a porter; `take` skips them until a reading is stored): %d" % len(wait))
        for f, t in sorted(wait.items()):
            print("    %s: %s" % (f, t["needs_reading"]))


def cmd_calls(a):
    """Each exe CALL instruction to the callees, from the facts store's disassembly (cite these, nothing near them)."""
    def facts(addr):
        p = os.path.join(FACTS, "0x%08X.json" % int(addr, 16))
        return json.load(open(p, encoding="utf-8"))["value"] if os.path.exists(p) else None
    for callee in a.callee:
        c = int(callee, 16)
        f = facts(callee)
        if f is None:
            print("%s: not in the facts store (chain.py prefetch, or read it through a sweep)" % callee)
            continue
        print("%s %s:" % (hexa(c), f.get("name")))
        for r in f.get("callers") or []:
            caller = r["address"] if isinstance(r, dict) else r
            g = facts(caller)
            sites = re.findall(r"^([0-9a-f]{8}): CALL 0x0*%x\b" % c, (g or {}).get("disassembly") or "", re.M | re.I)
            print("  from %s %s: %s" % (caller, (g or {}).get("name", "(no facts)"),
                                      ", ".join("0x" + s.upper() for s in sites) or "no direct CALL"))


def cmd_notes(a):
    """dev/ledger_notes.csv made whole: conflict markers dropped (the union of both sides), one row an address (the later
    wins), sorted, proper CSV. Rows with no decision, or `ported` (counted by citation instead), are dropped."""
    path = a.file
    lines = open(path, encoding="utf-8").read().splitlines()
    kept = [l for l in lines if not l.startswith(("<<<<<<< ", "=======", ">>>>>>> ")) and l.strip()]
    rows = {}
    for fields in csv.reader(kept):
        if not fields or fields[0].strip().lower() == "gog":
            continue
        gog, decision = fields[0].strip().lower(), (fields[1].strip() if len(fields) > 1 else "")
        if decision and decision != "ported":
            rows[gog] = (gog, decision, ",".join(fields[2:]).strip())
    out = io.StringIO()
    w = csv.writer(out, lineterminator="\n")
    w.writerow(("gog", "decision", "note"))
    for k in sorted(rows):
        w.writerow(rows[k])
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8", newline="") as f:
        f.write(out.getvalue())
    os.replace(tmp, path)


def cmd_inferences(a):
    """The inference register (dev/inferences.csv) as Markdown on stdout, for a person or agent to post to #169. Posts
    nothing: the gate's source of truth is the file."""
    import inferences
    print(inferences.markdown(inferences.load(a.file or os.path.join(REPO, inferences.PATH))))


def cmd_confirm(a):
    """The functions with ported differences compared again at master (the exe half is cached, so one comparison each).
    A difference gone from the new comparison is confirmed; one still there goes back to open, named."""
    chain = sys.modules["__main__"]
    state, st = states(a.run)
    # --open also re-compares the open differences: a later batch may have fixed one without citing it (11 of scr-8's
    # 11 were already right on master), and a difference gone at master is confirmed, never handed to a porter.
    kinds = ("ported", "open") if a.open else ("ported",)
    funcs = sorted({i.split("#")[0] for i, (s, _) in st.items() if s in kinds})
    if not funcs:
        print("nothing ported to confirm")
        return
    commit = git("rev-parse", "origin/master").strip()
    out = "%s-confirm-%s" % (a.run.rstrip("\\/"), commit[:8])
    if not os.path.exists(os.path.join(out, "state.json")):
        os.makedirs(out, exist_ok=True)
        dl = chain.daolib_head()
        snap = chain.snapshot(out, commit, dl)
        nodes = {k: {"status": "queued", "depth": 0, "via": [], "attempts": []} for k in funcs}
        chain.save(out, {"commit": commit, "daolib_commit": dl, "snapshot": snap, "purpose": state.get("purpose", "port"),
                         "readings": state.get("readings", 2), "critical": [], "stop": state.get("stop", []),
                         "roots": funcs, "nodes": nodes, "no_expand": True, "previous": os.path.abspath(a.run)})
    print("confirming %d functions in %s" % (len(funcs), out), flush=True)
    rc = subprocess.run([sys.executable, os.path.join(HERE, "chain.py"), "run", out, "--workers", str(a.workers),
                         "--model", "sonnet", "--big-model", "sonnet"]).returncode
    if rc:
        sys.exit("confirm run stopped (exit %d); run confirm again to resume" % rc)
    cur = load_state(out)
    known = all_diffs(a.run, state)
    confirmed, news = confirmed_of(a.run), {}
    p = os.path.join(a.run, "new_diffs.json")
    if os.path.exists(p):
        news = json.load(open(p, encoding="utf-8"))
    back, added = [], []
    for fn in funcs:
        v = cur["nodes"].get(fn) or {}
        if v.get("status") != "done":
            print("  %s not compared again (%s): its differences stay ported, unconfirmed" % (fn, v.get("status")))
            continue
        facts = chain.exe().facts(fn)
        now = {chain.block_of(facts, d["vanilla_address"]): d for d in (v.get("answer") or {}).get("differences") or []
               if d.get("kind") != "structural"}
        mine = {i: d for i, (f, d) in known.items() if f == fn}
        blocks = {chain.block_of(facts, d["vanilla_address"]) for d in mine.values()}
        for i, d in mine.items():
            was = st.get(i, ("",))[0]
            if was not in kinds:
                continue
            if chain.block_of(facts, d["vanilla_address"]) in now:
                if was == "ported":  # still there after a port: open again; an open one simply stays open
                    back.append(i)
            else:
                confirmed[i] = commit[:10]
        for b, d in now.items():
            if b not in blocks:  # what the port broke, or a difference the sweep missed
                i = "%s#c%s" % (fn, b)
                news[i] = {"function": fn, "difference": d, "commit": commit[:10]}
                added.append(i)
    with open(os.path.join(a.run, "confirmed.json"), "w", encoding="utf-8") as f:
        json.dump(confirmed, f, indent=1, sort_keys=True)
    with open(os.path.join(a.run, "new_diffs.json"), "w", encoding="utf-8") as f:
        json.dump(news, f, indent=1, sort_keys=True)
    if back:
        with open(os.path.join(a.run, "reopened.txt"), "a", encoding="utf-8") as f:
            f.write("".join("%s\t%s\n" % (i, commit[:10]) for i in back))
    print("confirmed %d; still different, open again: %s" % (sum(1 for c in confirmed.values() if c == commit[:10]),
                                                           ", ".join(back) or "none"))
    print("new differences, open: %s" % (", ".join("%s (%s)" % (i, news[i]["difference"].get("what", "")[:60])
                                                     for i in added) or "none"))


def all_diffs(run, state):
    """id -> (function, difference): the sweep's behavioural differences and the confirms' new ones."""
    out = {}
    for addr, v in state["nodes"].items():
        a = v.get("answer") or {}
        if v.get("status") == "done" and a:
            for n, d in enumerate(a.get("differences") or [], 1):
                if d.get("kind") != "structural":
                    out["%s#%d" % (addr, n)] = (addr, d)
    for i, (fn, d, _) in new_diffs_of(run).items():
        out[i] = (fn, d)
    return out


QUEUE = os.environ.get("CHAIN_QUEUE", r"C:\project\scratch\queue.json")
STALE_HOURS = 24


class Lock:
    """The queue's lock: one taker at a time, machine-wide (a lock file made exclusively; a stale one is broken after 60 s)."""

    def __enter__(self):
        import time
        self.path = QUEUE + ".lock"
        t0 = time.time()
        while True:
            try:
                os.close(os.open(self.path, os.O_CREAT | os.O_EXCL))
                return self
            except FileExistsError:
                if time.time() - os.path.getmtime(self.path) > 60:
                    os.remove(self.path)
                elif time.time() - t0 > 120:
                    sys.exit("queue lock held: %s" % self.path)
                time.sleep(0.5)

    def __exit__(self, *exc):
        os.remove(self.path)


def queue_load():
    return json.load(open(QUEUE, encoding="utf-8")) if os.path.exists(QUEUE) else {}


def queue_save(q):
    tmp = QUEUE + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(q, f, indent=1, sort_keys=True)
    os.replace(tmp, QUEUE)


def needs_reading(run=None):
    """The queue's needs-reading entries (a function a porter handed back with `release --fn`: no tag, a reason), of one
    run by its folder name or all."""
    return {f: t for f, t in queue_load().items() if t.get("needs_reading") and (run is None or t.get("run") == run)}


def has_reading(fn):
    """Whether the function has a reconciled reading in the chain cache (the lint's test of an unread function)."""
    return cr.extras.reconciled(cr.extras.reading_at(cr.cache_dir(), "0x%08X" % int(fn, 16)))


def call_graph(addr):
    """The function's direct callers and callees, from the facts store (empty when it isn't there)."""
    p = os.path.join(FACTS, "0x%08X.json" % int(addr, 16))
    if not os.path.exists(p):
        return set()
    v = json.load(open(p, encoding="utf-8"))["value"]
    out = set()
    for r in (v.get("callers") or []) + (v.get("callees") or []):
        x = r.get("address") if isinstance(r, dict) else r
        try:
            out.add(int(x, 16))
        except (TypeError, ValueError):
            continue
    return out


def cmd_take(a):
    """The next open functions of a run handed to one porter, all of each function's open differences together, and
    marked taken in the queue (queue.json) under the lock, so no two porters are ever given the same function. A taking
    older than a day whose differences are still open is released."""
    import time
    _, st = states(a.run)
    with Lock():
        q = queue_load()
        now = time.time()
        waiting = {}  # a tag whose branch has commits not yet on master is READY at the gate or SKIPPED for a rebase

        def has_work(tag):
            if tag not in waiting:
                waiting[tag] = unmerged(tag) > 0
            return waiting[tag]

        for f, t in list(q.items()):
            if t.get("needs_reading"):
                # A function handed to an issue (#NNN) waits for that issue's work, not for a reading: it already reads,
                # and freeing it gave every porter the same feature to hand back again.
                if has_reading(f) and not ISSUE.search(t["needs_reading"]):  # a reading is stored: free again
                    del q[f]
            elif now - t["at"] > STALE_HOURS * 3600 and t["tag"] != a.tag and not has_work(t["tag"]):
                del q[f]
        held = {f for f, t in q.items() if t["tag"] == a.tag}
        by_fn = {}
        for i, (s, _) in sorted(st.items()):
            f = i.split("#")[0]
            # The tag's own takings count as claimed in states(); they're still its work, so a second take returns them.
            if s == "open" or (s == "claimed" and f in held):
                by_fn.setdefault(f, []).append(i)
        mine = [f for f, t in q.items() if t["tag"] == a.tag and f in by_fn]
        free = [f for f in sorted(by_fn) if f not in q]
        if a.subsystem:
            subs = set(a.subsystem.split(","))
            nodes = load_state(a.run)["nodes"]
            free = [f for f in free if nodes[f].get("subsystem") in subs]
        # A caller and its callee are often one behaviour (a script command and the manager method it calls), so a
        # function whose direct caller or callee another tag holds is not handed out: two porters did one bark clear
        # and one party-leader reorder that way (2026-11-10).
        others = {int(f, 16) for f, t in q.items() if t["tag"] != a.tag and not t.get("needs_reading")}
        near = set(others)
        # A batch shares source files: the located Rust file groups the functions, whole groups first (portfiles.py).
        cites = portfiles.citation_index(REPO)
        nodes_all = load_state(a.run)["nodes"]
        files = {}

        def read(path):
            if path not in files:
                files[path] = cr.read_file(REPO, "origin/master", path)
            return files[path]

        locs = {f: portfiles.locate(int(f, 16), cites, read) or portfiles.from_reading(nodes_all[f].get("answer"))
                for f in free}
        picked = portfiles.order_for_take(free, locs, a.count, len(mine), ok=lambda f: not (call_graph(f) & near))
        take = mine + picked
        for f in take:
            q[f] = {"tag": a.tag, "run": os.path.basename(a.run.rstrip("\\/")), "at": q.get(f, {}).get("at", now)}
        queue_save(q)
    subprocess.run([sys.executable, os.path.join(HERE, "chain.py"), "spec", a.run], capture_output=True)  # every taken function has its spec
    path = os.path.join(a.run, "take-%s.txt" % a.tag)
    write_port_files(a.run, take, cites, read, a.tag)
    with open(path, "w", encoding="utf-8") as f:
        for fn in take:
            f.write("".join("%s\n" % i for i in by_fn[fn]))
        f.write("".join("port file: %s\n" % os.path.join(a.run, "port", "%s.md" % fn) for fn in take))
    print("%s: %d functions, %d differences in %s; port files in %s" % (
        a.tag, len(take), sum(len(by_fn[f]) for f in take), path, os.path.join(a.run, "port")))


def write_port_files(run, take, cites, read, tag=None):
    """<run>/port/<addr>.md for each taken function (portfiles.render)."""
    state = load_state(run)
    out = os.path.join(run, "port")
    os.makedirs(out, exist_ok=True)
    for fn in take:
        node = state["nodes"][fn]
        p = os.path.join(FACTS, "0x%08X.json" % int(fn, 16))
        facts = json.load(open(p, encoding="utf-8"))["value"] if os.path.exists(p) else None
        loc = portfiles.locate(int(fn, 16), cites, read)
        text = portfiles.render(fn, node.get("name"), node.get("answer"), loc, facts, REPO, FACTS, cites, read,
                                os.path.join(run, "spec", "%s.md" % fn), os.path.basename(run.rstrip("\\/")), hand=node.get("hand_settled"), tag=tag)
        with open(os.path.join(out, "%s.md" % fn), "w", encoding="utf-8") as f:
            f.write(text)


def unmerged(tag):
    """How many of port-<tag>'s commits have no patch-equal commit on origin/master (`git cherry`: the gate cherry-picks,
    so a pushed commit has another hash). 0 when the branch is gone."""
    r = subprocess.run(["git", "-C", REPO, "cherry", "origin/master", "port-%s" % tag], capture_output=True, text=True)
    return sum(1 for line in r.stdout.splitlines() if line.startswith("+")) if r.returncode == 0 else 0


def cmd_release(a):
    """A porter's takings given back after its batch is on master: the functions leave the queue. Refused while the tag's
    branch has commits not on master, since its ported functions would be handed out again before their citations land
    (2026-11-10: releasing a READY batch's tag gave its ports to the next porter, which redid them)."""
    if a.fn:
        return release_fn(a)
    n = unmerged(a.tag)
    if not a.force and n:
        sys.exit("%s: port-%s has %d commits not on master; release after its batch is pushed (or --force for work "
                 "that was abandoned)" % (a.tag, a.tag, n))
    with Lock():
        q = queue_load()
        gone = [f for f, t in q.items() if t["tag"] == a.tag]
        for f in gone:
            del q[f]
        queue_save(q)
    print("%s: released %d functions" % (a.tag, len(gone)))


def read_failed():
    """The functions a `chain.py read` could not reconcile (READ_FAILED), by address."""
    try:
        with open(READ_FAILED, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def unread_refusal(reason, fn, tag):
    """Why a hand-back is refused, or None. A function is handed back only when what it rests on cannot be read: the
    reason names those functions by address, and each has no decompile in facts\\ or a `chain.py read` of it already
    failed. A named function with a reconciled reading is ported from it; one never tried is read first. (Porters handed
    back whole batches as "the callee is unread" while every decompile was stored and the read was one command.)"""
    import extras
    if ISSUE.search(reason):
        return None
    named = sorted({hexa(int(x, 16)) for x in ADDRESS.findall(reason)} - {fn})
    if not named:
        return ("release --fn: the reason names no function. Name the unread functions this one rests on by address; a "
                "function that rests on nothing unread is ported, or left with a row in dev/ledger_notes.csv naming the "
                "exe fact that no player can meet it, or, when it is a feature of its own, handed to the issue filed for it "
                "(name it as #NNN)")
    failed = read_failed()
    settled = [x for x in named if extras.reconciled(extras.reading_at(CACHE, x))]
    untried = [x for x in named if x not in settled and x not in failed
               and os.path.isfile(os.path.join(FACTS, x + ".json"))]
    if settled:
        return "release --fn: %s already have a reconciled reading: port from it (%s)" % (
            " ".join(settled), os.path.join(CACHE, "exe"))
    if untried:
        return ("release --fn: %s have stored decompiles and no reading tried. Read them first, then port:\n"
                "    python tools/chain/chain.py read %s --tag %s" % (" ".join(untried), " ".join(untried[:5]), tag))
    return None


def release_fn(a):
    """One function of the tag's takings handed back without failing the batch: it stays in the queue, taken by no one,
    marked needs-reading with the reason, until a reading is stored for it (`take` frees it then; `open` lists it)."""
    import time
    if not a.reason or not a.reason.strip():
        sys.exit("release --fn needs --reason \"<why>\"")
    fn = hexa(int(a.fn, 16))
    refused = unread_refusal(a.reason, fn, a.tag)
    if refused:
        sys.exit(refused)
    with Lock():
        q = queue_load()
        t = q.get(fn)
        if not t or t.get("needs_reading") or t["tag"] != a.tag:
            sys.exit("%s: %s is not among its takings" % (a.tag, fn))
        q[fn] = {"tag": None, "run": t.get("run"), "at": time.time(), "needs_reading": a.reason.strip(), "from": a.tag}
        queue_save(q)
    print("%s: %s handed back, needs reading: %s" % (a.tag, fn, a.reason.strip()))


def cmd_claim(a):
    """Functions a porter found itself (a settler's register rows, not a run's differences) taken for its tag in the queue,
    under the lock, so a run's `take` doesn't hand them to another porter: all or none, refused if another tag holds any of
    them (2026-11-11: a settler and a sweep porter both ported 0x0074D0A0). `release <tag>` gives them back as any taking."""
    import time
    fns = ["0x%08X" % int(f, 16) for f in a.fn]
    with Lock():
        q = queue_load()
        held = {f: q[f]["tag"] for f in fns if f in q and q[f].get("tag") not in (None, a.tag)}
        if held:
            sys.exit("%s: held by other porters, not claimed: %s" % (
                a.tag, ", ".join("%s (%s)" % (f, t) for f, t in sorted(held.items()))))
        now = time.time()
        for f in fns:
            q[f] = {"tag": a.tag, "run": "claim", "at": q.get(f, {}).get("at", now)}
        queue_save(q)
    print("%s: claimed %d functions" % (a.tag, len(fns)))
    # No run hands a claimed function out now, so its open differences in any sweep are the claimer's too until it
    # releases: they're printed so they are seen, not left behind the claim (the overseer, 2026-11-11).
    for run, ids in claimed_differences(fns):
        print("  open in %s, now yours: %s" % (os.path.basename(run), " ".join(ids)))


def claimed_differences(fns):
    """(run, [difference id]) for each run with differences of these functions not yet ported (claimed or open)."""
    out = []
    for run in cr.extras.run_dirs():
        try:
            nodes = load_state(run)["nodes"]
        except (OSError, ValueError, KeyError):
            continue
        if not any(f in nodes for f in fns):
            continue
        _, st = states(run)
        ids = sorted(i for i, (s, _) in st.items() if i.split("#")[0] in fns and s in ("open", "claimed"))
        if ids:
            out.append((run, ids))
    return out


def add_commands(sp):
    m = sp.add_parser("claim", help="functions a porter found itself taken for its tag (all or none)")
    m.add_argument("tag")
    m.add_argument("fn", nargs="+", help="exe addresses")
    t = sp.add_parser("take", help="the next open functions of a run, taken for one porter")
    t.add_argument("run")
    t.add_argument("count", type=int)
    t.add_argument("tag")
    t.add_argument("--subsystem", help="only these subsystems (comma-separated)")
    r = sp.add_parser("release", help="a porter's takings given back, once its batch is on master")
    r.add_argument("tag")
    r.add_argument("--force", action="store_true", help="release even with commits not on master (abandoned work)")
    r.add_argument("--fn", help="hand back only this function (address), marked needs-reading with --reason; the batch goes on")
    r.add_argument("--reason", help="with --fn: why it cannot be ported without a reading")
    o = sp.add_parser("open", help="the sweep's differences by state; open ids to open_diffs.txt")
    o.add_argument("run")
    c = sp.add_parser("calls", help="the exe CALL instructions to each callee")
    c.add_argument("callee", nargs="+")
    n = sp.add_parser("notes", help="dev/ledger_notes.csv merged and normalised")
    n.add_argument("file")
    i = sp.add_parser("inferences", help="dev/inferences.csv as Markdown for #169 (prints; posts nothing)")
    i.add_argument("file", nargs="?")
    f = sp.add_parser("confirm", help="the ported differences' functions compared again at master")
    f.add_argument("run")
    f.add_argument("--workers", type=int, default=1)
    f.add_argument("--open", action="store_true", help="also re-compare the open differences' functions: those gone at "
                   "master are confirmed (fixed by a later batch without a citation)")
    return {"open": cmd_open, "calls": cmd_calls, "notes": cmd_notes, "inferences": cmd_inferences, "confirm": cmd_confirm, "take": cmd_take,
            "release": cmd_release, "claim": cmd_claim}
