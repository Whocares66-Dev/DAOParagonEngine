"""drive.py add <kind> <payload>... | list | run [--slots N] [--wait M]: the one driver of agent work. What it does and why
is the pipeline skill's (.claude/skills/pipeline/SKILL.md); a kind's settings and stages are its own skill's,
.claude/skills/<kind>-pipeline/SKILL.md (the `driver:` block of its frontmatter, its `## Stage:` sections). Here is only
where things are kept.

Queue: $DRIVE_QUEUE (else C:\\project\\scratch-tools\\work_queue.jsonl), one item a line, {"id", "kind", "payload"},
only ever appended to.
Records: $DRIVE_RECORDS (else $CHAIN_CACHE/drive)/<id>/record.json, the item's state and answers, beside its input and
every agent call's prompt and log; <batch>.batch.json, a batch's items, slot and where it got to; <batch>/check-<n>.log,
its checks' whole reports. An item's state is its record's alone: delete its folder to run it again.
Slots: beside the repository, drive-slot-<n> (worktree), -t<n> (build folder, copied from $DRIVE_WARM, else
C:\\project\\build-porters, when new) and -h<n> (cargo home), made once and kept (port.py's slots, with their own names).
The queue the batches go to is gate.sh's ($GATE_QUEUE); $DRIVE_RUNNER_LOG (else gate_runner.log beside it) says which
trains failed."""
import argparse
import concurrent.futures
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import textwrap
import time

import yaml

import packet as pk
import port
from port import sh

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = port.REPO
QUEUE = os.environ.get("DRIVE_QUEUE") or r"C:\project\scratch-tools\work_queue.jsonl"
RECORDS = os.environ.get("DRIVE_RECORDS") or os.path.join(pk.CACHE, "drive")
WARM = os.environ.get("DRIVE_WARM") or r"C:\project\build-porters"
SLOTS = os.path.join(os.path.dirname(REPO), "drive-slot-")
# A shipped script's disassembly, read-only and already built in the warm folder (crates/paragon-data/examples/disasm.rs): an
# agent builds nothing, and #226's investigation stopped for want of one.
DISASM = os.path.join(WARM, "debug", "examples", "disasm.exe").replace("\\", "/")
RUNNER_LOG = os.environ.get("DRIVE_RUNNER_LOG") or os.path.join(os.path.dirname(port.GATE_QUEUE), "gate_runner.log")
CHECK_RUNS = 3  # the batch's checks at most: principle 6, rerun until it compiles clean, three runs in all
POLL = 120  # seconds between looks at origin/master while gated batches wait for their train
MASTER_LOOKBACK = 2000  # origin/master's commits searched for a gated item's subject
# An agent's commit subject, at most: the skill asks for 120, and a line a little over is still the agent's own, far
# better than the summary's first sentence cut short (#466's 102-character subject became "Cause: the 0x0076FDB8 ...").
SUBJECT = 160
# Git's bash by PATH: a bare "bash" makes Windows take its own System32 bash.exe (WSL) first, which cannot read C:/ paths
# (the first issue run's batch checks all failed on it).
BASH = shutil.which("bash") or "bash"
UNKNOWN = "?"  # what an item naming no file stands in: such items batch together, but a batch of them waits on no
# other batch at work (each item stands in "?<its id>" there), since only a fix writes and the train catches a clash
VERDICTS = ("next", "close", "keep", "user", "fixed")
DONE = ("recorded", "failed")
SCHEMA = json.dumps({"type": "object", "additionalProperties": False,
                     "required": ["verdict", "summary", "question", "commit", "files"],
                     "properties": {"verdict": {"type": "string", "enum": list(VERDICTS)}, "summary": {"type": "string"},
                                    "question": {"type": "string"}, "commit": {"type": "string"},
                                    "files": {"type": "array", "items": {"type": "string"}}}})
# The agents read, edit, and look at the history and at the exe's code; they build nothing (principle 5).
TOOLS = ["Read", "Edit", "Write", "Grep", "Glob", "Bash(python tools/chain/packet.py:*)", "Bash(%s:*)" % port.CODE,
         "Bash(git diff:*)", "Bash(git status:*)", "Bash(git log:*)", "Bash(git show:*)", "Bash(git grep:*)",
         "Bash(tail:*)", "Bash(head:*)", "Bash(grep:*)", "Bash(sed -n:*)", "Bash(%s:*)" % DISASM]
# An investigation reads only: no Edit or Write, so it runs in one shared clean checkout, GATHERS at once, not in a slot
# (183 calls ran three wide on slots they did not need; the overseer, 2026-11-14).
READ_TOOLS = [t for t in TOOLS if t not in ("Edit", "Write")]
READER = os.path.join(os.path.dirname(REPO), "drive-read")  # that checkout: a worktree of origin/master, kept


def findings(report):
    """A check's report for its fixer: whole, or where it is too long for a prompt, its head and its tail, so neither the
    lint's and clippy's findings (at its head) nor the tests' (at its tail) are cut off."""
    if len(report) <= port.FINDINGS:
        return report
    half = port.FINDINGS // 2
    return report[:half] + "\n\n[... %d characters of the report left out ...]\n\n" % (len(report) - 2 * half) + report[-half:]


ANSWER = """
Answer with `verdict`: `next` to go on to the next stage, or the item's end: `close` (the reason in `summary`), `keep` (left open,
nothing to do now: the reason in `summary`), `user`
(the question for the user in `question`, standing alone) or `fixed` (the commit's one-line subject in `commit`). The
`summary` is what you found and did, as the record will keep it. With `next` from the first stage, `files`: the
repository's files the fix will touch, by their paths from its root (the fixes are batched by them, so two items that
touch one file are fixed one after the other, never side by side). Empty strings, and an empty `files`, for the fields
your verdict does not use."""
NEXT = "Your next stage on the same item: %s. The same rules.\n\n"
FINISH = ("Your turns ran out before you answered. Your edits are in the worktree as you left them (if the run was "
          "restarted since, they may be gone: `git status` says, and you redo what is missing). Finish this stage in as "
          "few steps as it takes, and answer.\n\n")
AGAIN = "The run stopped before your answer, and the worktree was put back to its last commit: do this stage again, whole.\n\n"
WRITER = """Your change's check (the writer's end: fmt, the lint, the rules, the PII guard, the workspace's clippy; no tests)
found the following. Fix every finding in this one pass, then answer as before; nothing builds while you write, and the
check runs again once you answer.

{report}"""
FIX = """The batch's check failed. Its whole report is below (and at {path}). Your item's files: {files}. Fix every finding
in your files or caused by your change, all of them in this one pass, then answer as before; nothing builds while you
write. The check runs again once every item's fixes are in.

{report}"""

ask = port.ask  # names the tests replace


def fetch():
    sh("git", "-C", REPO, "-c", "credential.helper=", "-c", "credential.helper=!gh auth git-credential", "fetch", "-q", "origin", "master")


def skill_text(name):
    return open(os.path.join(REPO, ".claude", "skills", name, "SKILL.md"), encoding="utf-8").read()


# A run's skills, read once: the code a run loaded and the settings it runs by come from the same commit for the run's
# whole life. A run read each batch's kind afresh, and a checkout moved to master under it gave its old mcp_config the
# new skill's "ghidra-dao/get_code" entries: a KeyError, and a batch crashed (2026-11-14).
SKILLS = {}


def skill(name):
    """A skill's text, read on the first ask in this process and kept."""
    if name not in SKILLS:
        SKILLS[name] = skill_text(name)
    return SKILLS[name]


def kind(name):
    """A kind's settings and stages: its skill's `driver:` block, with `stages` the [(name, text)] of its sections (the
    skill as the run first read it)."""
    try:
        text = skill(name + "-pipeline")
    except FileNotFoundError:
        sys.exit("no kind %r: .claude/skills/%s-pipeline/SKILL.md does not exist" % (name, name))
    _, front, body = text.split("---\n", 2)
    d = (yaml.safe_load(front) or {}).get("driver")
    if not d:
        sys.exit("%s-pipeline has no driver: block (the port kind still runs through port.py)" % name)
    if d.get("agents", "single") != "single":
        sys.exit("%s-pipeline: agents %r; the driver runs single agents (pair_judge is port.py's)" % (name, d["agents"]))
    stages = re.findall(r"^## Stage: (\S+)\n(.*?)(?=^## |\Z)", body, re.M | re.S)
    if not stages:
        sys.exit("%s-pipeline has no `## Stage:` sections" % name)
    return dict(d, name=name, stages=[(n, t.strip()) for n, t in stages])


def schema(k):
    """The answer's JSON schema: the kind's own (its `schema:` mapping, a read-only kind's rows) or the driver's."""
    return json.dumps(k["schema"]) if k.get("schema") else SCHEMA


def answer_text(k):
    """What the agent is told to answer: the kind's own `answer:` where it has its own schema, else the driver's."""
    return "\n" + k["answer"].strip() if k.get("answer") else ANSWER


def principles():
    """The principles every agent is given, from the pipeline skill: they are written there once."""
    text = skill("pipeline")
    return text[text.index("# The principles"):text.index("# The driver")].strip()


def item_id(kind_name, payload):
    return "%s-%s" % (kind_name, re.sub(r"[^\w.-]+", "_", str(payload)))


def items():
    if not os.path.exists(QUEUE):
        return []
    return [json.loads(l) for l in open(QUEUE, encoding="utf-8") if l.strip()]


def folder(i):
    return os.path.join(RECORDS, i)


def load(i):
    p = os.path.join(folder(i), "record.json")
    return json.load(open(p, encoding="utf-8")) if os.path.exists(p) else {"state": "queued"}


def write_json(path, value):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path + ".tmp", "w", encoding="utf-8") as f:
        json.dump(value, f, indent=1)
    os.replace(path + ".tmp", path)


def save(i, rec):
    write_json(os.path.join(folder(i), "record.json"), rec)


def cmd_add(a):
    kind(a.kind)  # an unknown kind is refused here, not met by a run
    have = {i["id"] for i in items()}
    os.makedirs(os.path.dirname(QUEUE), exist_ok=True)
    with open(QUEUE, "a", encoding="utf-8", newline="\n") as f:
        for p in a.payload:
            i = item_id(a.kind, p)
            if i in have:
                print("%s: already queued" % i)
                continue
            f.write(json.dumps({"id": i, "kind": a.kind, "payload": p}) + "\n")
            have.add(i)
            print("%s: queued" % i)


def cmd_list(a):
    for it in items():
        r = load(it["id"])
        said = r.get("question") if r.get("verdict") == "user" else r.get("why") or r.get("summary") or ""
        print("%-24s %-9s %-6s %s" % (it["id"], r["state"], r.get("verdict", ""), " ".join(said.split())[:110]))


# The gather.


def command(template, **values):
    """A kind's command, its words split before the values go in (a Windows path keeps its backslashes)."""
    return [w.format(**values) for w in shlex.split(template)]


GATHERS = 8  # items gathered at once: each is a few gh and git calls, waiting on the network and the disk


def gather(it, k):
    """The item's input, by its kind's gather command: kept as input.md, with the files it names in the record."""
    rec = load(it["id"])
    if rec["state"] != "queued":
        return rec
    rc, out = sh(*command(k["gather"], payload=it["payload"]), cwd=REPO)
    if rc:
        rec.update(state="failed", why="the gather failed: " + out.strip()[-500:])
    else:
        first, _, rest = out.partition("\n")
        files = first[len("files:"):].split() if first.startswith("files:") else []
        os.makedirs(folder(it["id"]), exist_ok=True)
        with open(os.path.join(folder(it["id"]), "input.md"), "w", encoding="utf-8") as f:
            f.write(rest if first.startswith("files:") else out)
        rec.update(state="gathered", kind=it["kind"], payload=it["payload"], files=files)
    save(it["id"], rec)
    return rec


# Batching.


def batches(todo, size):
    """`todo`'s items [(id, files)] in batches of at most `size`: items that name a file in common go together (an item
    that names none counts as naming UNKNOWN, so they batch together too), each group in the queue's order and cut where
    it is full: the pieces take() fills batches from."""
    groups = []  # [(files, ids)], each item in one
    for i, files in todo:
        fs = set(files) or {UNKNOWN}
        touching = [g for g in groups if g[0] & fs]
        groups = [g for g in groups if not any(g is t for t in touching)]
        groups.append((fs.union(*(g[0] for g in touching)), [j for g in touching for j in g[1]] + [i]))
    order = {i: n for n, (i, _) in enumerate(todo)}
    pieces = []
    for _, ids in sorted(groups, key=lambda g: min(order[j] for j in g[1])):
        ids.sort(key=order.get)
        pieces += [ids[n:n + size] for n in range(0, len(ids), size)]
    return pieces


def batch_files(b):
    """The files a batch at work holds: those its items name, and for one naming none a stand-in of its own."""
    return {f for i in b["items"] for f in load(i).get("files") or [UNKNOWN + i]}


def take(waiting, working, files, size=1):
    """A batch made when a slot is free: the first waiting piece that shares no file with a batch at work, filled with
    the next such pieces of its kind while they fit in `size`, all taken off `waiting`; None when no piece is free.
    Disjoint items share a batch's one check (18 of 25 checked batches had held one fixed item), and the fill is made
    here, against what is at work, so one shared file holds back only its own piece, not the batch it was filled into
    (the issue rerun's two idle slots, 2026-11-14; the overseer)."""
    taken = None
    for b in list(waiting):
        if files(b) & working:
            continue
        if taken is None:
            taken = {**b, "items": list(b["items"])}
        elif b["kind"] == taken["kind"] and len(taken["items"]) + len(b["items"]) <= size:
            taken["items"] += b["items"]
        else:
            continue
        waiting.remove(b)
    return taken


# One item through its agent stages.


def head(wt):
    return sh("git", "rev-parse", "HEAD", cwd=wt)[1].strip()


def changed(wt):
    return [l[3:].strip().strip('"') for l in sh("git", "status", "--porcelain", cwd=wt)[1].splitlines() if l.strip()]


def discard(wt):
    sh("git", "reset", "-q", "--hard", cwd=wt)
    sh("git", "clean", "-fdq", cwd=wt)


def subject(answer, rec, k):
    """A commit's first line: the agent's, where it has the form asked for (one line, the project's voice), else the
    summary's first sentence; then the kind's reference to the item, unless it is there already."""
    line = " ".join((answer.get("commit") or "").split()).rstrip(".")
    if not 15 <= len(line) <= SUBJECT or port.FIRST_PERSON.search(line):
        line = " ".join(answer.get("summary", "").split()).split(". ")[0][:SUBJECT].rstrip(".") or "%s %s" % (k["name"], rec["payload"])
    ref = k.get("ref", "").format(payload=rec["payload"])
    return line if not ref or ref in line else "%s %s" % (line, ref)


def commit_item(wt, env, message):
    """Everything the item changed, formatted and committed: the commit's hash, or None when nothing changed."""
    port.fmt_changed(wt, env)
    sh("git", "add", "-A", cwd=wt)
    if sh("git", "diff", "--cached", "--quiet", cwd=wt)[0] == 0:
        return None
    sh("git", "commit", "-q", "-m", message, cwd=wt)
    return head(wt)


def files_of(wt, c):
    return [l for l in sh("git", "show", "--name-only", "--format=", c, cwd=wt)[1].splitlines() if l.strip()]


def cheap(wt, env):
    gate = os.path.join(wt, "tools", "chain", "gate.sh").replace("\\", "/")
    return sh(BASH, gate, "cheap", wt.replace("\\", "/"), env["CARGO_TARGET_DIR"].replace("\\", "/"), cwd=wt, env=env)


def writers_end(i, rec, a, k, wt, env):
    """The writer's end (principle 6a): `gate.sh cheap` over the item's change before its commit, its whole report sent
    back to the same session, which fixes everything at once; at most CHECK_RUNS runs in all. The answer to commit by:
    the last `fixed` one. (14 of 15 failed batch checks failed on the lint, a compile or a conflict, each a whole check.)"""
    for n in range(1, CHECK_RUNS + 1):
        rc, out = cheap(wt, env)
        os.makedirs(folder(i), exist_ok=True)
        with open(os.path.join(folder(i), "cheap-%d.log" % n), "w", encoding="utf-8") as f:
            f.write(out)
        if rc == 0 or n == CHECK_RUNS or port.STOP:
            return a
        log = os.path.join(folder(i), "writer.%d.jsonl" % n)
        again, cost, turns, minutes, rec["session"] = ask(WRITER.format(report=findings(out)), wt, env, k["model"], log, rec["session"],
                                                         SCHEMA, str(k.get("effort", "")), TOOLS, int(k.get("turns", 80)), k.get("mcp"))
        rec.update(cost=max(rec.get("cost", 0.0), cost), turns=rec.get("turns", 0) + turns, minutes=round(rec.get("minutes", 0.0) + minutes, 1))
        rec.setdefault("answers", []).append({"stage": "writer-%d" % n, **again})
        if again.get("verdict") != "fixed":
            return a
        a = again
    return a


def work(it, k, wt, env, stop_at=None, read_only=False):
    """The item's agent stages, from where its record stands, in one session. Ends `written` (its commit made),
    `verdict` (closed or for the user, recorded at once) or `failed`; left `working` when the run stops. With `stop_at`,
    an item that goes on to that stage stops there instead, `investigated`, with the files its answer named: the first
    phase of a run, whose fixes are then batched by those files. `read_only`: the agent has no Edit or Write, and the
    worktree is the shared clean checkout, which nothing puts back (nothing in it changed)."""
    i, rec = it["id"], load(it["id"])
    tools = (READ_TOOLS if read_only else TOOLS) + list(k.get("tools") or [])

    def drop():
        if not read_only:
            discard(wt)

    while rec["state"] in (("gathered", "working") if stop_at else ("gathered", "working", "investigated")):
        n = rec.get("stage", 0)
        name, text = k["stages"][n]
        if rec.get("session") and rec.get("press"):
            prompt = FINISH + answer_text(k)
        elif rec.get("session"):
            prompt = (AGAIN if rec.get("asking") else "") + (NEXT % name if rec.get("asked") else "") + text + answer_text(k)
        else:
            given = open(os.path.join(folder(i), "input.md"), encoding="utf-8").read()
            prompt = "\n\n".join([principles(), "# Your stage: " + name, text + answer_text(k), "# The item: %s\n\n%s" % (i, given)])
        rec.update(state="working", stage=n, asking=True, press=False)
        save(i, rec)
        log = os.path.join(folder(i), "%s.%d.jsonl" % (name, len(rec.get("answers", []))))
        a, cost, turns, minutes, rec["session"] = ask(prompt, wt, env, k["model"], log, rec.get("session"), schema(k),
                                                      str(k.get("effort", "")), tools, int(k.get("turns", 80)), k.get("mcp"))
        v = a.get("verdict")
        if v not in VERDICTS and port.STOP:  # cut short by a usage limit or the service: the same stage again next run
            save(i, rec)
            return rec
        rec.update(asking=False, asked=True, cost=max(rec.get("cost", 0.0), cost), turns=rec.get("turns", 0) + turns,
                   minutes=round(rec.get("minutes", 0.0) + minutes, 1))
        rec.setdefault("answers", []).append({"stage": name, **a})
        if v == "next" and n + 1 < len(k["stages"]):
            rec["stage"] = n + 1
            if a.get("files"):  # what the fix will touch, read in the code: the gather's guess gives way to it
                rec["files"] = sorted(set(a["files"]))
            if stop_at is not None and n + 1 >= stop_at:
                drop()
                # Batched by what the investigation found alone: one that named nothing stands alone (batch_files).
                rec.update(state="investigated", files=sorted(set(a.get("files") or [])))
        elif v in ("close", "keep", "user"):
            drop()
            rec.update(state="verdict", verdict=v, summary=a["summary"], question=a.get("question", ""))
        elif v == "fixed":
            a = writers_end(i, rec, a, k, wt, env)
            s = subject(a, rec, k)
            c = commit_item(wt, env, s + "\n\n" + textwrap.fill(" ".join(a["summary"].split()), 120))
            if c:
                rec.update(state="written", verdict="fixed", summary=a["summary"], subject=s, files=files_of(wt, c))
            else:
                rec.update(state="failed", why="answered fixed with no change")
        elif v not in VERDICTS and not rec.get("pressed"):  # cut short (its turns ran out): once, the same session finishes, its edits kept
            rec.update(pressed=True, press=True)
        else:
            drop()
            rec.update(state="failed", why="no verdict at stage %s: %s" % (name, a.get("summary", "")[:300]))
        save(i, rec)
    if rec["state"] == "verdict":
        record(i, rec, k)
    return rec


# The batch's check.


def owners(report, recs):
    """The items a check's report names a file of; all of them when it names none of theirs."""
    text = report.replace("\\", "/")
    named = [i for i, r in recs.items() if any(f in text for f in r.get("files", []))]
    return named or list(recs)


def ours(wt):
    """The batch's commits, oldest first, as [(hash, subject)]: those on the slot that origin/master lacks."""
    out = sh("git", "log", "--reverse", "--format=%H%x09%s", "origin/master..HEAD", cwd=wt)[1]
    return [tuple(l.split("\t", 1)) for l in out.splitlines() if "\t" in l]


def fold(wt, env, recs, owner=None):
    """What is left uncommitted in the slot (an item's fix pass, or the check's own fmt and clippy fixes) folded into the
    commit of the item it belongs to: `owner`, else the last item that touched the file, else the last item."""
    if not changed(wt):
        return
    port.fmt_changed(wt, env)
    files = changed(wt)
    by = {}
    for f in files:
        o = owner or next((i for i in reversed(list(recs)) if f in recs[i].get("files", [])), list(recs)[-1])
        by.setdefault(o, []).append(f)
    commits = dict((s, h) for h, s in ours(wt))
    for o, fs in by.items():
        sh("git", "add", "-A", "--", *fs, cwd=wt)
        target = commits.get(recs[o]["subject"])
        sh("git", "commit", "-q", *(["--fixup=" + target] if target else ["-m", "fixup! " + recs[o]["subject"]]), cwd=wt)
        recs[o]["files"] = sorted(set(recs[o].get("files", [])) | set(fs))
    base = sh("git", "merge-base", "HEAD", "origin/master", cwd=wt)[1].strip()
    rc, _ = sh("git", "rebase", "-q", "-i", "--autosquash", base, cwd=wt, env=dict(env, GIT_SEQUENCE_EDITOR="true"))
    if rc:  # a fixup that no longer applies by itself stays its own commit: the gate takes it as it is
        sh("git", "rebase", "--abort", cwd=wt)


def check(wt, env):
    gate = os.path.join(wt, "tools", "chain", "gate.sh").replace("\\", "/")
    return sh(BASH, gate, "check", wt.replace("\\", "/"), env["CARGO_TARGET_DIR"].replace("\\", "/"), cwd=wt, env=env)


def check_batch(b, k, wt, env):
    """gate.sh check over the batch, its findings to their items' sessions, at most CHECK_RUNS runs: (passed, report's
    path, its PASS lines)."""
    recs = {i: load(i) for i in b["items"] if load(i)["state"] == "written"}
    path, out = None, ""
    for n in range(1, CHECK_RUNS + 1):
        rc, out = check(wt, env)
        path = os.path.join(RECORDS, b["name"], "check-%d.log" % n)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as f:
            f.write(out)
        fold(wt, env, recs)
        if rc == 0 or n == CHECK_RUNS or port.STOP:
            break
        for i in owners(out, recs):
            r = recs[i]
            log = os.path.join(folder(i), "fix.%d.jsonl" % n)
            a, cost, turns, minutes, r["session"] = ask(FIX.format(path=path, files=" ".join(r["files"]), report=findings(out)),
                                                        wt, env, k["model"], log, r["session"], SCHEMA, str(k.get("effort", "")), TOOLS,
                                                        int(k.get("turns", 80)), k.get("mcp"))
            r.update(cost=max(r.get("cost", 0.0), cost), turns=r.get("turns", 0) + turns)
            r.setdefault("answers", []).append({"stage": "fix-pass-%d" % n, **a})
            fold(wt, env, recs, owner=i)
            save(i, r)
    for i, r in recs.items():
        save(i, r)
    return rc == 0, path, [l.strip() for l in out.splitlines() if l.startswith("PASS ")]


# The first phase: each item's first stage alone, in any free slot.


def reader():
    """The investigations' checkout: a worktree of origin/master beside the repository, kept and moved to master's head
    for each run (fetched by the run), clean."""
    if not os.path.isdir(READER):
        sh("git", "-C", REPO, "worktree", "add", "-q", "--detach", READER, "origin/master")
    sh("git", "checkout", "-q", "--detach", "origin/master", cwd=READER)
    discard(READER)
    return READER


def investigate(ids, k, width=GATHERS):
    """Each item's first stage, `width` at once, read only, in the one shared clean checkout (an investigation edits
    nothing and builds nothing, so it needs no slot): the items end `investigated`, or with their verdict recorded. The ids
    that broke. A read-only kind's whole work is this phase (cmd_run)."""
    broke = []
    wt, env = reader(), dict(os.environ)

    def one(i):
        if port.STOP:
            return
        try:
            work({"id": i}, k, wt, env, stop_at=1, read_only=True)
        except Exception:  # one item's fault stops no other
            import traceback
            print("FAILED %s: %s" % (i, traceback.format_exc()[-1500:]), flush=True)
            broke.append(i)

    with concurrent.futures.ThreadPoolExecutor(width) as pool:
        list(pool.map(one, ids))
    return broke


# A batch, in its slot.


def batch_path(name):
    return os.path.join(RECORDS, name + ".batch.json")


def slot(n, at):
    target = SLOTS + "t" + str(n)
    if not os.path.isdir(target) and os.path.isdir(WARM):  # a warm folder copied, never a cold one made (principle 11)
        rc = subprocess.run(["robocopy", WARM, target, "/E", "/MT:16", "/NFL", "/NDL", "/NJH", "/NJS", "/NP"],
                            capture_output=True).returncode
        if rc >= 8:  # robocopy's codes under 8 are success
            shutil.rmtree(target, ignore_errors=True)
    return port.slot(str(n), at, prefix=SLOTS)


def run_batch(b):
    """A batch's items through their stages one after another in its slot, then its check, its queue line and the
    record of each fixed item once the train has pushed it. The batch's file says where it got to."""
    k = kind(b["kind"])
    wt, env = slot(b["slot"], b.get("head") or port.base())
    for i in b["items"]:
        if port.STOP:
            return b
        work({"id": i}, k, wt, env)
        b["head"] = head(wt)
        write_json(batch_path(b["name"]), b)
    if port.STOP:
        return b
    written = [i for i in b["items"] if load(i)["state"] == "written"]
    if not written:
        b["state"] = "done"
    else:
        passed, path, checks = check_batch(b, k, wt, env)
        commits = [h for h, _ in ours(wt)]
        sh("git", "branch", "-f", "drive/" + b["name"], "HEAD", cwd=wt)
        if passed:
            rc, out = sh(BASH, os.path.join(wt, "tools", "chain", "gate.sh").replace("\\", "/"), "push", b["name"], *commits, cwd=wt)
            b["state"] = "queued" if rc == 0 else "failed"
            for i in written:
                r = load(i)
                r.update(state="gated" if rc == 0 else "failed", batch=b["name"], commits=commits, checks=checks,
                         why="" if rc == 0 else "gate.sh push failed: " + out.strip()[-300:])
                save(i, r)
        else:
            b["state"] = "failed"
            for i in written:
                r = load(i)
                r.update(state="failed", batch=b["name"], why="the batch's check failed after %d runs: %s" % (CHECK_RUNS, path))
                save(i, r)
    write_json(batch_path(b["name"]), b)
    print("batch %s: %s (%s)" % (b["name"], b["state"], ", ".join("%s %s" % (i, load(i)["state"]) for i in b["items"])), flush=True)
    return b


# The record.


def record(i, rec, k):
    """The kind's record command over the item's outcome (result.json beside its record): `recorded` once it ran; a
    failure is kept in the record and tried again by the next run."""
    result = os.path.join(folder(i), "result.json")
    write_json(result, {"verdict": rec["verdict"], "summary": rec.get("summary", ""), "question": rec.get("question", ""),
                        "commit": rec.get("landed", ""), "checks": rec.get("checks", []),
                        "answer": (rec.get("answers") or [{}])[-1]})  # the agent's whole last answer: a read-only kind's rows
    rc, out = sh(*command(k["record"], payload=rec["payload"], result=result), cwd=REPO)
    if rc == 0:
        rec.update(state="recorded", posted=out.strip()[-500:])
        rec.pop("record_error", None)
    else:
        rec["record_error"] = out.strip()[-2000:]
    save(i, rec)
    return rec


def failed_at_train(rec, runner):
    """Whether a train took the item's batch off the queue (its failing batch) or skipped one of its commits: the runner's
    log read by port.train_outcome, the one reading for both drivers."""
    state, skipped = port.train_outcome(runner, rec["batch"])
    return state == "dropped" or any(c.startswith(s) or s.startswith(c) for c in rec.get("commits", []) for s in skipped)


def landings():
    """Gated items whose subject is on origin/master now are recorded; those whose batch a train failed or skipped are
    failed. The number still gated."""
    gated = [(it["id"], load(it["id"])) for it in items() if load(it["id"])["state"] == "gated"]
    if not gated:
        return 0
    fetch()
    on_master = {}
    for l in sh("git", "-C", REPO, "log", "origin/master", "-n", str(MASTER_LOOKBACK), "--format=%H%x09%s")[1].splitlines():
        h, _, s = l.partition("\t")
        on_master.setdefault(s, h)
    runner = open(RUNNER_LOG, encoding="utf-8", errors="replace").read() if os.path.exists(RUNNER_LOG) else ""
    left = 0
    for i, rec in gated:
        if rec["subject"] in on_master:
            rec.update(state="landed", landed=on_master[rec["subject"]])
            save(i, rec)
            record(i, rec, kind(rec["kind"]))
        elif failed_at_train(rec, runner):
            rec.update(state="failed", why="a train failed or skipped batch %s (%s)" % (rec["batch"], RUNNER_LOG))
            save(i, rec)
        else:
            left += 1
    return left


def cmd_run(a):
    fetch()
    port.base()
    os.makedirs(RECORDS, exist_ok=True)
    for it in items():  # a record that a stopped run left unposted
        r = load(it["id"])
        if r["state"] in ("verdict", "landed"):
            record(it["id"], r, kind(it["kind"]))
    landings()
    # A batch a stopped run left goes on in its own slot; the other items are gathered and batched afresh.
    open_batches = [json.load(open(os.path.join(RECORDS, f), encoding="utf-8")) for f in sorted(os.listdir(RECORDS))
                    if f.endswith(".batch.json")]
    resumed = [b for b in open_batches if b.get("state") == "working"]
    held = {i for b in resumed for i in b["items"]}
    waiting, broke = [], []
    for name in dict.fromkeys(it["kind"] for it in items()):
        k = kind(name)
        mine = [it for it in items() if it["kind"] == name and it["id"] not in held]
        # Gathers wait on gh and git, not the machine: 83 issues one by one took ~20 s each before any agent began.
        with concurrent.futures.ThreadPoolExecutor(GATHERS) as gathering:
            recs = list(gathering.map(lambda it: gather(it, k), mine))
        ids = [it["id"] for it, r in zip(mine, recs) if r["state"] in ("gathered", "working", "investigated")]
        if k.get("read_only"):  # nothing written, so no slot, check or train: its items read at once, --slots wide
            broke += investigate([i for i in ids if load(i)["state"] in ("gathered", "working")], k, a.slots)
            continue
        if len(k["stages"]) > 1:  # the first phase: every item's first stage, so its fix is batched by what it found
            broke += investigate([i for i in ids if load(i)["state"] in ("gathered", "working")], k)
        todo = [(i, load(i).get("files", [])) for i in ids if load(i)["state"] == ("investigated" if len(k["stages"]) > 1 else "gathered")]
        waiting += [{"kind": name, "items": b} for b in batches(todo, int(k.get("batch", 1)))]

    slots = sorted(set(range(1, a.slots + 1)) | {b["slot"] for b in resumed})
    free, running = list(slots), {}
    with concurrent.futures.ThreadPoolExecutor(len(slots)) as pool:
        while resumed or waiting or running:
            if port.STOP:
                resumed, waiting = [], []
            for n in list(free):
                b = next((r for r in resumed if r["slot"] == n), None)
                if b:
                    resumed.remove(b)
                elif not any(r["slot"] in free for r in resumed):
                    b = take(waiting, set().union(*(batch_files(x) for x in running.values())), batch_files,
                             int(kind(waiting[0]["kind"]).get("batch", 1)) if waiting else 1)
                    if not b:
                        break
                    b.update(name="%s-%s-%d" % (b["kind"], time.strftime("%m%d-%H%M%S"), n), slot=n, state="working")
                    write_json(batch_path(b["name"]), b)
                else:
                    continue
                free.remove(n)
                running[pool.submit(run_batch, b)] = b
            if not running:
                break
            done, _ = concurrent.futures.wait(running, return_when=concurrent.futures.FIRST_COMPLETED)
            for f in done:
                b = running.pop(f)
                free.append(b["slot"])
                if f.exception():
                    import traceback
                    print("FAILED %s: %s" % (b["name"], "".join(traceback.format_exception(f.exception()))[-1500:]), flush=True)
                    broke.append(b["name"])
    if port.STOP:
        print("STOPPED: %s; run the same command again to go on" % port.STOP[0])
    else:
        until = time.time() + a.wait * 60
        while landings() and time.time() < until:
            time.sleep(POLL)
        left = landings()
        if left:
            print("%d items still wait for their train; `drive.py run` again records them" % left)
    cmd_list(a)
    if broke:
        sys.exit(1)


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sp = ap.add_subparsers(dest="cmd", required=True)
    p = sp.add_parser("add")
    p.add_argument("kind")
    p.add_argument("payload", nargs="+")
    sp.add_parser("list")
    p = sp.add_parser("run")
    p.add_argument("--slots", type=int, default=2)
    p.add_argument("--wait", type=int, default=60, help="minutes to wait for the trains of the batches queued, to record them")
    a = ap.parse_args()
    {"add": cmd_add, "list": cmd_list, "run": cmd_run}[a.cmd](a)


if __name__ == "__main__":
    main()
