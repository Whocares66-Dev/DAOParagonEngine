"""port.py list | run <addr>... | train: the port pipeline's driver. The steps and how they are used are the port-pipeline
skill's (.claude/skills/port-pipeline/SKILL.md); here is only where things are kept.

State: $PORT_RECORDS (else $CHAIN_CACHE/port)/pair-<k>.json, written as each step of a batch ends.
Records: <addr>/record.json there (outcome, the answers, cost), beside every agent call's prompt and log, and
<batch>.batch.json; a batch's commits are branch port/<batch>.
Slots: beside the repository, as every Paragon worktree is (crates/paragon-assets/build.rs finds DAOLib and its pins there):
port-slot-a<k>, -b<k> (worktrees), -ta<k>, -tb<k> (build folders) and -ha<k>, -hb<k> (cargo homes sharing the
downloaded crates, so that agents' cargo calls do not queue on one lock), made once and kept.
The agents' effort is $PORT_EFFORT; the queue `train` writes is $GATE_QUEUE."""
import argparse
import concurrent.futures
import csv
import itertools
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time

import packet as pk

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.environ.get("PARAGON_REPO") or os.path.dirname(os.path.dirname(HERE))
SLOTS = os.path.join(os.path.dirname(REPO), "port-slot-")  # a slot's folders are this and t, h or nothing, then its name
# How much of an error or failure list goes back to a porter: all of it in practice. A list cut to its last few
# thousand characters showed a porter some failures, so it fixed those and ran again to see the rest.
FINDINGS = 40000
RECORDS = os.environ.get("PORT_RECORDS") or os.path.join(pk.CACHE, "port")
# Opus at medium effort, Fable to compare: on ten functions (2026-11-12) it had the better outcome on three and Sonnet at
# high effort on one, for a third more money; half of Sonnet's pairs disagreed and went to the stronger agent anyway.
EFFORT = os.environ.get("PORT_EFFORT", "medium")  # the agents' effort level (claude --effort); empty is the CLI's default
LIMIT_MINUTES = 40  # one agent call
# A rejected rate-limit event, not the word: every call's log carries a rate_limit_event, "allowed" while under the limit
# (one at 98% of the week's ended a call that failed for another reason and stopped the run, 2026-11-14).
USAGE_LIMIT = re.compile(
    r'hit your (?:5-hour |weekly |usage |daily )?limit|"rate_limit_info":\{"status":"rejected"|HTTP 429|usage limit reached', re.I
)
STOP = []  # why no more functions start: a usage limit, or the budget spent
NOT_READ = re.compile(r"(did not|didn.t|could not|couldn.t|have not|haven.t) (read|check|trace|resolve|verify|confirm)|unverified|not (checked|verified|traced|resolved)", re.I)
GATE_QUEUE = os.environ.get("GATE_QUEUE", r"C:\project\scratch-tools\gate_queue.txt")  # gate.sh's default too
RUNNER_LOG = os.environ.get("PORT_RUNNER_LOG") or os.path.join(os.path.dirname(GATE_QUEUE), "gate_runner.log")
CODE = "python %s" % os.path.join(HERE, "packet.py").replace("\\", "/")  # any exe function's code, by address
# What agents were refused in the first runs and had a use for: reading a callee's code out of the facts store (they
# wrote Python against its JSON), and piping a command's output through tail, head or grep. Editing stays with Edit.
# No build command (principle 5): an agent writes the whole function, and the script checks it once, at the item's end
# (two compiles a session were its longest turns, and the first was clean for 98% of 1,514 functions).
TOOLS = ["Read", "Edit", "Write", "Grep", "Glob", "Bash(%s:*)" % CODE,
         "Bash(git diff:*)", "Bash(git status:*)", "Bash(git log:*)", "Bash(tail:*)", "Bash(head:*)", "Bash(grep:*)", "Bash(sed -n:*)"]
SUBJECT = 90  # characters of a commit's subject after the function's name and address
FIRST_PERSON = re.compile(r"\b(I|I'm|I've|I'd|my|we|our)\b")
SCHEMA = json.dumps({"type": "object", "additionalProperties": False, "required": ["verdict", "summary", "commit", "contract", "left", "needs"],
                     "properties": {"verdict": {"type": "string", "enum": ["same", "changed", "cannot"]},
                                    "summary": {"type": "string"}, "commit": {"type": "string"},
                                    "contract": {"type": "array", "items": {"type": "object", "additionalProperties": False, "required": ["behaviour", "test"],
                                                 "properties": {"behaviour": {"type": "string"}, "test": {"type": "string"}}}},
                                    "left": {"type": "array", "items": {"type": "object", "additionalProperties": False, "required": ["address", "reason"],
                                             "properties": {"address": {"type": "string"}, "reason": {"type": "string"}}}},
                                    "needs": {"type": "array", "items": {"type": "string"}}}})
BRIEF = """You port ONE function of Dragon Age: Origins' exe into Paragon, its Rust and Bevy reimplementation. The packet
below is your reference: the function's whole decompile and disassembly (the disassembly is the authority where they
disagree, except on a line the packet marks) and Paragon's Rust citing it. What it calls is listed by reference:
`{code} <0xADDRESS>...` prints any exe functions' decompile and disassembly, and Paragon's Rust for a callee is at the
path and line given. Open a reference whenever your answer depends on it. You have the whole codebase: know what the
code does by reading it before you touch it.

The script takes you through stages, one message each: port, contract, tests, and pass if a test fails. Do only the
stage you are given, then answer. Nothing is built while you write: no build command, not cargo itself. The script
type-checks your change once, at the end of the tests stage, and runs the tests over the batch; it sends you everything
that fails. Every command is run from the worktree's root, alone: no cd, no `&&`. Do not commit.

"""
STAGES = {
    "port": """STAGE: PORT. Port the function, from its code. Read Paragon's Rust for it and what that Rust calls, and make
Paragon do what the function does: the whole rule, in idiomatic Rust inside the module that already does this work. No
second copy of state, no parallel path. crates/paragon-core is plain Rust without Bevy, and the only crate whose tests are run
before the work is merged: a rule you write or change that needs no Bevy type, device or file goes there, in its
subsystem's module, and the app calls it. That holds for a rule you change too: where the function's Rust sits in the
app (crates/paragon) and its rule needs no Bevy, the rule moves into core with your change and the app keeps only the
glue that needs Bevy (a query, a component, a clip handed to the player). Never add game logic to the app. Code you are
not changing is not moved. A new port is named for its exe function
in snake case and its doc gives the function's name and address. No magic numbers: a number a reader would wonder about
(a threshold, an epsilon, a flag, a tuning value) is a named const whose doc gives where it comes from (the exe address
holding it, a table, a file); one whose reason is plain where it stands (a half, a doubling, a turn in degrees) stays a
number. Rust that already does what the function does stays exactly as it is. Port only what shipped play reaches: a
branch no caller or shipped file can take (a null the caller never passes, an overflow past any real value, a table
the install never lacks) is not code to add; it goes in `left` with the caller or the census of the files that rules it
out. Write no tests in this
stage. Answer `changed` if you changed code, `same` if Paragon already did all of it, or `cannot` with the addresses you
need in `needs` when the functions' code does not settle something. Also `cannot`, saying what is needed, when the
port needs native code (native/ or DAOLib: you cannot build it, so declare no extern function that is not there) or a
new dependency between crates. Leave `contract`, `left` and `commit` empty.""",
    "contract": """STAGE: CONTRACT. From the exe function's code, extract its contract: what it promises its callers, one
behaviour an item, in `contract` (leave each item's `test` empty for now). What is only an accident of how the exe is
built is incidental: list each in `left`, with its instruction's address and the reason, which cites code (an exe
address or a Rust path). "I did not check" is not a reason. The exe's own undefined behaviour (a read of uninitialised
or out-of-range memory, x87 width) is not listed at all. Change no file in this stage.""",
    "tests": """STAGE: TESTS. Turn the contract into tests, in the `#[cfg(test)] mod tests` of the Rust file that does the
work, calling public functions only: one test for each item, and a test for each interaction with the functions it
calls or is called by that is easy to get wrong. A test already there that is wrong is corrected to what the exe does;
one that pins nothing the function promises is deleted. Each test says what the exe does, whatever your port does.
Where the source names a value, a test uses that constant; a test's own values are plain. A test makes its own data:
you cannot open the game's files, so no test asserts what one of them holds. A test opens no graphics device, window,
sound device or Flash player: tests run side by side, and one that made a device killed the whole test binary. Test
the rule through a function of plain values; a function with nothing to test without a game file or a device is
answered `cannot`, saying so. Answer with the same
`contract`, each item now naming its test fn, and with `commit`: your whole change (port and tests) as one line of the
project's history, at most {subject} characters, saying what Paragon now does, or what the tests now pin where you
changed no code. The script puts the function's name and address in front of it, so give neither. Present tense, no
"I", nothing about how you worked or what you ran.""".replace("{subject}", str(SUBJECT)),
    "pass": """STAGE: PASS. The script ran the lint, clippy and the tests over the batch your function is in, all of them,
and this is everything that fails:

{why}

Put right everything here that is yours, all of it in this one pass: the next check costs a build and a round, and the
script runs it once you answer. For a failing test, work out from the exe's code which is wrong, the port or the test, and fix
that one. Never bend either to make the other pass. Answer with the contract as it now stands, and with `commit`: what
this fix changes, as one line of the project's history (the same form as before).""",
    "rebase": """STAGE: REBASE. Before the batch's check, the script brings the batch onto master as it now stands, one commit
at a time. Your commit "{subject}" conflicts with what master has gained since the batch began, in: {files}. The files
in the worktree hold the conflict with its three sections (`<<<<<<<` yours as master has it, `|||||||` the base,
`=======`, then your commit's, `>>>>>>>`). Resolve every one of them in place: keep what master gained and put your
change on top of it, as the exe's code has it; remove every marker. Nothing else changes, nothing is built. Answer with
the contract as it stands and with `commit` as before.""",
}
JUDGE = """Two agents were given this function independently and their outcomes differ. Their changes are below (an
empty diff means that agent judged Paragon already the same); agent A's is in the worktree now. Decide from the
function's own code, not from either agent: go through the same stages yourself, with their work and your reading of
the differences to draw on, and leave the worktree right. Where they disagree on what may be left, you rule: port it,
or leave it with the reason in the fn's doc and the item in `left`. Do not port a case the game cannot reach. Where
an agent put a rule that needs no Bevy into the app (crates/paragon), it goes into core: the app holds only what
needs Bevy.

## Agent A's change
```diff
{a}
```

## Agent B's change
```diff
{b}
```

## What each left
A: {ua}
B: {ub}

## Why the script called them different
{why}

"""


JUDGE_ONE = """One agent audited this function (it is ported already, so it had one reading) and changed its code. Its
change is below and in the worktree now. Review it against the function's own code, not the agent's word: go through the
same stages yourself, with its work to draw on, and leave the worktree right: keep what the exe's code bears out, correct
what it does not, and undo what is not the function's. Where it left something, you rule: port it, or leave it with the
reason in the fn's doc and the item in `left`. Do not port a case the game cannot reach. A rule that needs no Bevy goes
into core: the app holds only what needs Bevy.

## The agent's change
```diff
{a}
```

## What it left
{ua}

## Why the script sent it to you
{why}

"""

# The ledger's states of a function that has had a look: it is audited with one reading, and the judge reviews only a
# change to its code (the user, 2026-11-14: in the last run 318 of 888 such functions ended with no code change, each
# after two readings and a judge). A function not yet ported keeps two independent readings and the judge on difference.
ONE_READING = ("ported", "cited")


DECIDED = ("not-needed", "replaced")


def decided():
    """The functions the ledger has decided are not ported (dev/ledger_notes.csv: not-needed, or replaced by Bevy or a Rust
    design), as ints. Neither listed nor run: in the run of 2026-11-14, 279 of the audits went on such functions, with 1,015
    more listed, readings of code already settled not to port (the rule of 2026-11-07, which chain.py kept and port.py lost)."""
    rows = csv.DictReader(open(os.path.join(REPO, "dev", "ledger_notes.csv"), encoding="utf-8"))
    return {int(r["gog"], 16) for r in rows if r["decision"] in DECIDED}


def audited(addrs):
    """Those of `addrs` the ledger has as ported or cited: read once, one reading each."""
    want = {int(a, 16) for a in addrs}
    found = set()
    for r in csv.DictReader(open(os.path.join(REPO, "dev", "exe_ledger.csv"), encoding="utf-8")):
        if r["state"] in ONE_READING and r["gog"] and int(r["gog"], 16) in want:
            found.add(int(r["gog"], 16))
    return sorted(a for a in addrs if int(a, 16) in found)


ENVIRONMENT = re.compile(r"failed to run custom build command|linking with `[^`]+` failed")


def fails_by_itself(out, declared):
    """Whether a build's failure is the machine's and no agent's: a build script, or a link. One link is the batch's own:
    every symbol it lacks is a name the worktree's Rust declares (`declared(name)`), a native function the shim does not
    have. A link lacking any other symbol is the machine's (anon.<hash>.llvm.<hash>: a build was killed and left its
    incremental cache corrupt; taken for the batch's, that cost batch b2-1112-185855 all five functions)."""
    lacks = re.findall(r"undefined symbol: (\S+)", out)
    return bool(ENVIRONMENT.search(out)) and not (lacks and all(declared(s) for s in lacks))


def cargo(*args, cwd, env):
    """Cargo through the worktree's tools/build.ps1, which gives every build its priority, job limit and job object. A
    link that fails by itself is tried once more without the build folder's incremental cache, which a killed build
    leaves corrupt. A build that still fails by itself stops the run, with the build's own words (two batches once
    spent every pass on one, and the linker's message was never kept)."""
    build = lambda: sh("pwsh", "-NoProfile", "-File", os.path.join("tools", "build.ps1"), *args, cwd=cwd, env=env)
    declared = lambda s: re.fullmatch(r"\w+", s) and sh("git", "grep", "-q", "-w", "-F", s, "--", "crates", cwd=cwd)[0] == 0
    t0 = time.time()
    rc, out = build()
    # One line a call, its command and seconds: where a batch check's three or four minutes go is kept nowhere else.
    try:
        with open(os.path.join(RECORDS, "cargo-times.log"), "a", encoding="utf-8") as f:
            f.write("%s\t%s\t%.0f\t%s\t%s\n" % (time.strftime("%m-%d %H:%M:%S"), os.path.basename(cwd), time.time() - t0, rc,
                                               " ".join(args)))
    except OSError:
        pass
    if fails_by_itself(out, declared) and "linking with" in out and env.get("CARGO_TARGET_DIR"):
        shutil.rmtree(os.path.join(env["CARGO_TARGET_DIR"], "debug", "incremental"), ignore_errors=True)
        rc, out = build()
    if fails_by_itself(out, declared) and not STOP:
        # The whole output kept: on 2026-11-14 a native step under paragon-assets's build script failed in one slot and the
        # message kept only the panic line, so what failed and why was lost (a rerun passed and overwrote its logs).
        kept = os.path.join(RECORDS, "build-fails-by-itself-%s.log" % time.strftime("%m%d-%H%M%S"))
        with open(kept, "w", encoding="utf-8") as f:
            f.write("cargo %s\nin %s\n\n%s" % (" ".join(args), cwd, out))
        STOP.append("the build fails by itself, not by the batch's code, in %s (the whole output: %s):\n%s" % (cwd, kept, "\n".join(
            l for l in out.splitlines() if re.search(r"^error|= note|rust-lld|panicked|LNK\d|CMake Error|vcpkg|failed", l))[-FINDINGS:]))
    return rc, out


def sh(*cmd, cwd=None, env=None, timeout=3600):
    p = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=timeout)
    return p.returncode, (p.stdout or "") + (p.stderr or "")


BASE = []


def base():
    """The commit a run's batches begin on, but for one that follows another in its Rust file: origin/master as it stood
    when the run began. The ref itself moves under a run (every worktree shares it, and any fetch moves it)."""
    if not BASE:
        BASE.append(sh("git", "-C", REPO, "rev-parse", "origin/master")[1].strip())
    return BASE[0]


def slot(name, at, prefix=SLOTS):
    """The slot's worktree clean at a commit (where its batch begins, or where a stopped batch had got to), with its
    build folder and cargo home: (worktree, env). `prefix` is where the slot's folders begin (drive.py keeps its own)."""
    wt, target, home = (prefix + p + name for p in ("", "t", "h"))
    cold = not os.path.isdir(target)
    if not os.path.isdir(wt):
        sh("git", "-C", REPO, "worktree", "add", "--detach", wt, base())
    if not os.path.isdir(home):  # the crates are the machine's own, by junction; only the lock file is the slot's
        os.makedirs(home)
        real = os.environ.get("CARGO_HOME") or os.path.join(os.path.expanduser("~"), ".cargo")
        for d in ("registry", "git"):
            sh("cmd", "/c", "mklink", "/J", os.path.join(home, d), os.path.join(real, d))
    sh("git", "checkout", "--detach", "-f", at, cwd=wt)
    sh("git", "clean", "-fdq", cwd=wt)
    # build.ps1's defaults (#503): our crates incremental by the dev profile, the dependencies through sccache, shared
    # with every other folder. Forcing CARGO_INCREMENTAL=1 would make sccache refuse every compile.
    env = dict(os.environ, CARGO_TARGET_DIR=target, CARGO_HOME=home, CARGO_NET_OFFLINE="true")
    if cold:
        # The app's first type-check in a new build folder is ten minutes (9m40s measured, 7 to 34 s after an edit),
        # which is the agents' limit for one command: twelve agent calls were cut off in theirs and waited on it in
        # loops, one for 35 minutes. So the script does that one, before any agent.
        cargo("check", "-p", "paragon", "--tests", cwd=wt, env=env)
    return wt, env


def cut_short(last, tail):
    """Why a call that gave no answer is the service's doing and not the agent's word, or None: a usage limit, or an
    error of the API (`last` is the call's result event, `tail` the end of its log). Such a call stops the run. Taken
    for an agent's `cannot`, sixteen minutes of 403s at a lapsed login wrote thirteen functions off as `cannot`."""
    if last.get("structured_output"):
        return None
    if USAGE_LIMIT.search(tail):
        return "a usage limit was hit"
    if last.get("terminal_reason") == "api_error" or last.get("api_error_status"):
        return "the agents cannot be reached (API error %s): %s" % (last.get("api_error_status"), " ".join(str(last.get("result")).split())[:160])
    return None


def mcp_allowed(entries):
    """A kind's `mcp` entries as allowed tools: "server" allows all its tools, "server/tool" that one alone (the Ghidra
    server's read tools without its renames and patches, whose one writer is addr-lib-agent)."""
    return ["mcp__" + e.replace("/", "__") for e in entries or []]


def mcp_config(entries, path):
    """The project's .mcp.json cut to the servers `entries` name ("server" or "server/tool"), written to `path`: the path."""
    servers = dict.fromkeys(e.split("/")[0] for e in entries)
    every = json.load(open(os.path.join(REPO, ".mcp.json"), encoding="utf-8"))["mcpServers"]
    with open(path, "w", encoding="utf-8") as f:
        json.dump({"mcpServers": {s: every[s] for s in servers}}, f)
    return path


def ask(prompt, wt, env, model, log, session=None, schema=SCHEMA, effort=None, tools=None, turns=80, mcp=None):
    """One message to an agent on a worktree, in a new session or the one given: (answer, cost, turns, minutes, session).
    The message and every event of the run go to `log` (stream-json); with no answer, a port's is `cannot`. `effort`
    and `tools` are a kind's own (drive.py); a port's are EFFORT and TOOLS. `turns` caps the call's turns. `mcp` names the
    project's MCP servers (.mcp.json) a kind's agent gets, read-only ones such as ghilana: safe mode, which drops every
    MCP server, is then off, so the project's CLAUDE.md is loaded too."""
    # A model may carry its own effort, "opus:xhigh": the judge's, when it is the porters' model at another effort.
    model, _, own = model.partition(":")
    effort = (own or EFFORT) if effort is None else effort
    t0 = time.time()
    with open(log[:-6] + ".prompt.md", "w", encoding="utf-8") as f:
        f.write(prompt)
    cmd = ["claude", "-p", "--model", model, "--max-turns", str(turns), "--output-format", "stream-json", "--verbose",
           "--json-schema", schema, "--strict-mcp-config", *(["--effort", effort] if effort else []),
           # Nothing of the project's own setup is loaded (its instructions, skills, plugins and hooks), and only the tools
           # a porter uses: the brief and the packet are the whole of what it is told (42k tokens of context a call became 8k).
           *([] if mcp else ["--safe-mode"]), "--tools", "Read,Edit,Write,Grep,Glob,Bash",
           *(["--mcp-config", mcp_config(mcp, log[:-6] + ".mcp.json")] if mcp else []),
           *(["--resume", session] if session else []),
           "--allowedTools", *(tools or TOOLS), *mcp_allowed(mcp), "--add-dir", os.path.join(pk.CACHE, "facts")]
    with open(log, "w", encoding="utf-8") as out:
        try:
            rc = subprocess.run(cmd, input=prompt, stdout=out, stderr=subprocess.STDOUT, text=True, encoding="utf-8", cwd=wt,
                                env=env, timeout=LIMIT_MINUTES * 60).returncode
        except subprocess.TimeoutExpired:  # a stall: the agent is killed and its function goes to the stronger one
            rc = "timeout after %d min" % LIMIT_MINUTES
    last = {}
    for line in open(log, encoding="utf-8", errors="replace"):
        if line.startswith("{") and '"type":"result"' in line.replace(" ", ""):
            last = json.loads(line)
    text = open(log, encoding="utf-8", errors="replace").read()
    why = cut_short(last, text[-4000:])
    # An agent that never started (no result, nothing in its log, a failing exit: 0xC0000142 when the console it would
    # inherit is closing) is the machine failing, not the function: the run stops, as for a limit. On 2026-11-14 the
    # audit run's console closed under it and it recorded 1,244 functions `cannot` in two minutes, each an empty log.
    if not why and not last and not text.strip() and rc not in (0, None):
        why = "an agent could not start (exit %s, nothing in %s): the machine, not the function" % (rc, log)
    if why:
        STOP.append(why)
    answer = last.get("structured_output") or {"verdict": "cannot", "summary": "no answer (exit %s)" % rc, "commit": "",
                                                "contract": [], "left": [], "needs": [], "equivalent": False, "keep": "neither",
                                                "differences": ["the comparison gave no answer (exit %s)" % rc]}
    return answer, last.get("total_cost_usd") or 0.0, last.get("num_turns") or 0, (time.time() - t0) / 60, last.get("session_id") or session


def files_of(diff):
    return re.findall(r"^diff --git a/(\S+)", diff, re.M)


def split_tests(text):
    """(code, tests) of a Rust file: the tests are its last top-level `#[cfg(test)]` item, to the end."""
    i = text.rfind("\n#[cfg(test)]\n")
    return (text, "") if i < 0 else (text[:i + 1], text[i + 1:])


def head(wt):
    return sh("git", "rev-parse", "HEAD", cwd=wt)[1].strip()


def dirty(wt):
    return bool(sh("git", "status", "--porcelain", cwd=wt)[1].strip())




def no_contract(a):
    """Why an answer's contract is not one: empty, or it says a thing was not read."""
    said = NOT_READ.search(a["summary"] + " " + " ".join(x["reason"] for x in a["left"]))
    if not a["contract"]:
        return "there is no contract in your answer: list what the function promises its callers, one behaviour an item"
    if said:
        return "your answer says \"%s\": read it (`%s <0xADDRESS>` prints any function) and answer from the code" % (said.group(0), CODE)
    return None


def test_names(a):
    return [item["test"].split("::")[-1].strip("`() ") for item in a["contract"]]


def untested(a, wt, env):
    """Why an answer's tests are not its contract's: an item naming no test fn in the worktree. No type-check here: the
    batch's check, minutes later in the same worktree, sends a compile error to the same session; the type-check after
    each function cost about 24 s, ran 399 times and caught 5 (the user's decision, 2026-11-14)."""
    missing = [n for n in test_names(a) if not re.fullmatch(r"\w+", n) or sh("git", "grep", "--untracked", "-q", "-E", r"fn %s([^0-9A-Za-z_]|$)" % n, "--", "crates", cwd=wt)[0] != 0]
    if missing or not a["contract"]:
        return "these items of your contract name no test fn that exists in the worktree: %s" % (", ".join(missing) or "(no contract)")
    return None


def subject(name, addr, a, fallback):
    """A commit's first line: the function, then the agent's one line where it has the form asked for (one line, in the
    project's voice, no longer than SUBJECT), else `fallback`. The agent's account of its own work is never a subject:
    whole summaries, cut at 400 characters and beginning "I added", once went to master as subjects."""
    line = " ".join((a.get("commit") or "").split()).rstrip(".").removeprefix("%s %s: " % (name, addr))
    if not 15 <= len(line) <= SUBJECT or FIRST_PERSON.search(line):
        line = fallback
    return "%s %s: %s" % (name, addr, line)


def message(name, addr, a, fallback):
    """A function's commit message: its subject, then what the change stands on: the contract, and what was left."""
    one = lambda text: " ".join(text.split())
    body = ["", "Contract:"] + ["- " + one(i["behaviour"]) for i in a["contract"]]
    if a["left"]:
        body += ["", "Left unported:"] + ["- %s: %s" % (one(i["address"]), one(i["reason"])) for i in a["left"]]
    return "\n".join([subject(name, addr, a, fallback)] + body)


def fmt_changed(wt, env):
    """rustfmt on the worktree's changed .rs files alone. `cargo fmt --all` formatted the whole workspace after every
    function, judge pass and fix pass, 23 to 27 s each, where the changed files take under a second (2026-11-14)."""
    changed = [l[3:].strip().strip('"') for l in sh("git", "status", "--porcelain", "--", "crates", cwd=wt)[1].splitlines()
               if l[:2].strip() != "D" and l.rstrip().endswith(".rs")]
    if changed:
        sh("rustfmt", "--edition", "2024", *changed, cwd=wt, env=env)


def commit(wt, env, message):
    """What the worktree holds under crates and dev, formatted and committed; the commit's hash, or None when nothing
    changed. Anything an agent left elsewhere (a scratch file at the root was once committed) is thrown away."""
    fmt_changed(wt, env)
    sh("git", "add", "-A", "--", *(d for d in ("crates", "dev") if os.path.isdir(os.path.join(wt, d))), cwd=wt)
    sh("git", "checkout", "-q", "--", ".", cwd=wt)
    sh("git", "clean", "-fdq", cwd=wt)
    if sh("git", "diff", "--cached", "--quiet", cwd=wt)[0] == 0:
        return None
    sh("git", "commit", "-q", "-m", message, cwd=wt)
    return head(wt)


def stages(addr, wt, env, model, intro, folder, name, session=None, before=0.0):
    """One agent through port, contract and tests for one function, on the worktree as it stands, each stage's answer
    checked by the script and sent back once when refused. Its change is one commit; a function it cannot do, or a
    stage still refused, leaves the worktree as it was. `session` goes on in a session that already knows the code (the
    comparison of this function, or the agent's last function in the same Rust file), which had cost `before`."""
    r = {"slot": name, "folder": folder, "session": session, "before": before, "total": before, "cost": 0.0, "turns": 0, "minutes": 0.0,
         "sent_back": [], "commits": [], "failed": None}

    def say(stage, text, again=""):
        a, c, t, m, r["session"] = ask(text, wt, env, model, os.path.join(folder, "%s.%s%s.jsonl" % (name, stage, again)), r["session"])
        # A session's cost is its running total: this function's is what was added since it began in the session.
        r.update(total=max(r["total"], c), cost=max(r["cost"], c - before), turns=r["turns"] + t, minutes=round(r["minutes"] + m, 1))
        return a

    def stage(stage, text, problem):
        a = say(stage, text)
        why = None if a["verdict"] == "cannot" else problem(a)
        if why:
            r["sent_back"].append("%s: %s" % (stage, why.splitlines()[0][:160]))
            a = say(stage, "The script does not take that. Put this right, then answer again:\n" + why, ".again")
            why = None if a["verdict"] == "cannot" else problem(a)
        return a, why

    # The one check at the item's end (principle 5): the tests stage's, which type-checks the whole change.
    a, why = stage("port", intro + STAGES["port"], lambda a: None)
    ported = a["verdict"] == "changed"
    for name_, problem in (("contract", no_contract), ("tests", lambda a: untested(a, wt, env))):
        if a["verdict"] != "cannot" and not why:
            a, why = stage(name_, STAGES[name_], problem)
    if a["verdict"] == "cannot" or why:
        sh("git", "reset", "-q", "--hard", cwd=wt)
        sh("git", "clean", "-fdq", cwd=wt)
    else:
        c = commit(wt, env, message(pk.facts(addr)["name"], addr, a, "ported from the exe's code, with its contract's tests"
                                    if ported else "its contract pinned by tests; the code already matched"))
        r["commits"] += [c] if c else []
    r.update(answer=a, failed=why)
    return r


def diff_of(wt, r):
    return "".join(sh("git", "show", "--format=", c, cwd=wt)[1] for c in r["commits"])


# A file of tests: a crate's tests/ folder or a tests.rs module, all of it tests though it holds no #[cfg(test)].
TEST_FILE = re.compile(r"(^|/)tests/.*\.rs$|(^|/)tests\.rs$")


def code_of(text):
    """A Rust file with every top-level `#[cfg(test)]` item taken out, not only the last: core's files hold several
    since the tests moved into src (world.rs eight), and a test added to an earlier one read as code, so the one-reading
    rule sent 29 of 36 tests-only audits to the judge (the overseer, 2026-11-14)."""
    out, lines, i = [], text.split("\n"), 0
    while i < len(lines):
        if lines[i].rstrip() == "#[cfg(test)]":
            i += 1
            while i < len(lines) and lines[i].startswith("#["):  # more attributes on the same item
                i += 1
            if i < len(lines) and not lines[i].rstrip().endswith(";"):  # a block: to its closing brace at column 0
                while i < len(lines) and lines[i].rstrip() != "}":
                    i += 1
            i += 1
            continue
        out.append(lines[i])
        i += 1
    return "\n".join(out)


def code_changed(wt, r):
    """Whether a function's commits touch anything but tests: some file's code, outside its test items and test files,
    differs."""
    for c in r["commits"]:
        for f in files_of(sh("git", "show", "--format=", c, cwd=wt)[1]):
            if TEST_FILE.search(f.replace("\\", "/")):
                continue
            old, new = (sh("git", "show", "%s:%s" % (rev, f), cwd=wt) for rev in (c + "~1", c))
            if not f.endswith(".rs") or code_of(old[1] if old[0] == 0 else "") != code_of(new[1] if new[0] == 0 else ""):
                return True
    return False


def owners(wt, done, why):
    """The functions a failure is given to, the most exact way that finds any: those whose contract's tests it names
    together with those whose commits last changed a line it names (`path:line`, by git blame); else those whose commits
    touch a file it names; else all of them. Five functions in one file were each sent the lint's report of one
    function's two lines, round after round, and one answered `cannot` at its fifth (0x00A35C90). The named tests and
    lines are joined, not the first found alone: a report of one function's failing test and another's lint and clippy
    lines went to the first alone, which failed and was reverted, and the other's lines went on to the train
    (b7-1115-181845)."""
    by_test = {i for i, r in enumerate(done) if any(n and re.search(r"\b%s\b" % re.escape(n), why) for n in test_names(r["answer"]))}
    text = why.replace("\\", "/")
    whose = {c: i for i, r in enumerate(done) for c in r["commits"]}
    by_line = set()
    for path, line in set(re.findall(r"(crates/[\w./-]+\.rs):(\d+)", text)):
        blamed = sh("git", "blame", "-l", "-s", "-L", "%s,%s" % (line, line), "HEAD", "--", path, cwd=wt)[1].split(" ")[0].lstrip("^")
        if blamed in whose:
            by_line.add(whose[blamed])
    return [done[i] for i in sorted(by_test | by_line)] or [r for r in done if any(f in text for f in files_of(diff_of(wt, r)))] or done


# The crates whose clippy and tests the batch's check runs itself, each with its package and its test targets: the rules
# and the bindings (the gate's train clippies the whole workspace, gate.sh). The shim's bindings are here since trains 183311 and 185258 were the first to see
# a batch's lint there, a native function it declared that the shim does not have, and a test that fails over the
# install. The app's build, and so its tests' run, stays the train's. The last of the three says whether every test of
# those targets is run or only the batch's own: the core's unit tests are all run, so that a batch which breaks one
# already there is told (b2-1112-221055 broke one, passed its check and failed its train). They are one binary that the
# batch's own tests build anyway, so all of them cost seconds. The core's tests folder is 75 more binaries, each rebuilt
# after a change to the crate: run in every check from 00:05 to 01:42 on 2026-11-13, they took a batch's last checks
# from about 3.6 minutes to 6 and more and the run from about 65 functions an hour to 45, so they stay the train's
# until that folder is one binary. The bindings' suite reads the install and stays the batch's own tests.
APP = "crates/paragon/"  # the app's folder: a batch that touches it has the app linted at its check
GUI = "crates/paragon-gui/"  # the interface crate: linted where touched, as the app (a warning there failed train 043437)
FEATURES = {"paragon": ("--features", "remote"), "paragon-gui": ("--features", "ruffle")}  # each linted as the train builds it
CHECKED = {"crates/paragon-core/": ("paragon-core", ("--lib",), True),
           "crates/paragon-assets/": ("paragon-assets", ("--lib", "--tests"), False)}


def run_tests(wt, env, tests):
    """The batch's tests run, with the whole suite of a crate CHECKED says to run whole: a list of what fails, empty when
    nothing does. Every crate is run, and the app type-checked, whatever an earlier one gave: an agent is shown all of
    it in one round. A named test in a crate the check runs must be seen to pass; a test anywhere else cannot be run
    without building the app, so the app is type-checked with its tests (once for the batch) and the test runs in the
    train."""
    tests = sorted({t for t in tests if re.fullmatch(r"\w+", t)})
    ran, found = set(), []
    for folder, (package, targets, whole) in CHECKED.items():
        mine = [t for t in tests if sh("git", "grep", "-q", "-E", r"fn %s([^0-9A-Za-z_]|$)" % t, "--", folder, cwd=wt)[0] == 0]
        ran.update(mine)
        if mine or whole:
            rc, out = cargo("test", "-p", package, *targets, *([] if whole else ["--"] + mine), cwd=wt, env=env)
            unseen = [t for t in mine if not re.search(r"\b%s \.\.\. ok" % re.escape(t), out)]
            if rc or unseen:
                head = ("the crate's tests fail (cargo test -p %s %s), one of the batch's or one already there that its change breaks"
                        if whole else "the batch's tests fail (cargo test -p %s %s -- <them>)") % (package, " ".join(targets))
                found.append(head + ":\n" + "\n".join(
                    [l for l in out.splitlines() if re.search(r"^error|panicked|assertion|^\s+(left|right):|FAILED|^\s+-->|undefined symbol", l)]
                    + ["did not run: " + t for t in unseen if not rc])[-FINDINGS:])
    if ran != set(tests):
        rc, out = cargo("check", "-p", "paragon", "--tests", cwd=wt, env=env)
        if rc:
            found.append("the app's tests do not type-check (cargo check -p paragon --tests):\n" + "\n".join(
                l for l in out.splitlines() if re.search(r"^error|^\s+-->", l))[-FINDINGS:])
    return found


OWN_PLACE = re.compile(r"^\s+--> (crates|tools|native)[\\/]")


def own_warnings(out):
    """Each warning of a clippy run whose place is in the repository, with its place (a dependency's are capped, and a
    cargo note has no place)."""
    found, warning = [], None
    for line in out.splitlines():
        if line.startswith("warning"):
            warning = line
        elif OWN_PLACE.match(line):
            if warning:
                found += [warning, line]
            warning = None
        elif line and not line[0].isspace():
            warning = None
    return found


def batch_check(wt, env, log, tests, since):
    """The batch's one check, on the worktree as committed, cheapest first: the lint over everything the batch adds (no
    build: it always runs), then clippy (its --fix pass went: a whole second clippy pass each check, the overseer measured,
    now that every warning goes back to its writer as a finding)
    over the core crate and any other of CHECKED the batch changes (the type-check and its lints, no code generated;
    the agents only type-check, and the first train failed on two lints in their tests), then the tests (run_tests),
    built only when clippy compiled: a test build is the dear part, and over code that does not compile it reports
    nothing. A warning of ours is a finding, as -D warnings made it, but does not stop the tests. `since` is where the
    batch began. None, or what fails: all of it answered together, so one round shows the agents everything."""
    touched = files_of(sh("git", "diff", since, "HEAD", cwd=wt)[1])
    packages = [p for folder, (p, _, _) in CHECKED.items() if p == "paragon-core" or any(f.startswith(folder) for f in touched)]
    # The app is linted too where the batch touched it, as the train lints it: an app warning met first at the train cost
    # a failed train, a bisect and the batch (two on 2026-11-14, a test module's order in creature/gore.rs one). Its
    # tests stay the train's.
    if any(f.startswith(APP) for f in touched):
        packages.append("paragon")
    if any(f.startswith(GUI) for f in touched):
        packages.append("paragon-gui")
    diff = sh("git", "diff", since, "HEAD", cwd=wt)[1]
    with open(log + ".diff", "w", encoding="utf-8") as f:
        f.write(diff)
    found = []
    rc, out = sh(sys.executable, os.path.join(HERE, "lint.py"), log + ".diff", cwd=wt)
    if rc:
        found.append("the lint flags:\n" + out[-FINDINGS:])
    # The rules guard (principle 14), as the gate runs it: seconds, no build. Met first at the train, a batch's two dead
    # #[allow]s failed train 112512 and held three good batches through a three-build bisect.
    rc, out = sh(sys.executable, os.path.join(HERE, "rules.py"), since, log + ".diff", cwd=wt)
    if rc:
        found.append("the rules guard refuses (only the keeper changes what counts as an error: take it out, or say in "
                     "your answer why the rule is wrong):\n" + out[-FINDINGS:])
    compiled = True
    for p in packages:
        # The app with the train's features (gate.sh: --features paragon/remote): linted without them, the code only the
        # remote control calls (scripting.rs's queue_player_order) is dead, and every batch touching the app failed on it.
        # The interface crate with `ruffle`, as the app's default `gui` feature builds it in the train: without it the Flash
        # player (player.rs, behind the feature) was not compiled, and its warning was met first at train 071152.
        clippy = ("clippy", "--keep-going", "-p", p, "--all-targets") + FEATURES.get(p, ())
        rc, out = cargo(*clippy, cwd=wt, env=env)
        if rc:
            compiled = False
            found.append("does not compile (cargo %s); no tests were built:\n" % " ".join(clippy) + "\n".join(
                l for l in out.splitlines() if re.search(r"^error|^\s+-->", l))[-FINDINGS:])
        elif own_warnings(out):
            found.append("clippy warns (cargo %s):\n" % " ".join(clippy) + "\n".join(own_warnings(out))[-FINDINGS:])
    if compiled:
        found += run_tests(wt, env, tests)
    return "\n\n".join(found) or None


def settle(wt, env, results, model, log, since):
    """The batch checked once, and what fails given to the functions it is theirs to fix (`owners`), each agent fixing
    its own in its own session; twice, then what still fails marks those functions."""
    for attempt in range(3):
        why = batch_check(wt, env, log, [t for r in results.values() for t in test_names(r["answer"])], since)
        if not why or STOP:  # passed, or the run is stopping (a limit, a build that fails by itself): no agent is asked
            return
        done = [r for r in results.values() if r["commits"]]
        for r in owners(wt, done, why):
            if attempt == 2 or not r["session"]:
                r["failed"] = why
                continue
            r["sent_back"].append("pass: %s" % why.splitlines()[min(1, len(why.splitlines()) - 1)][:160])
            a, c, t, m, _ = ask(STAGES["pass"].format(why=why), wt, env, r.get("model", model), os.path.join(r["folder"], "%s.pass.%d.jsonl" % (r["slot"], attempt)), r["session"])
            r.update(answer=a if a["contract"] else r["answer"], cost=r["cost"] + max(0.0, c - r["total"]), total=max(r["total"], c),
                     turns=r["turns"] + t, minutes=round(r["minutes"] + m, 1))
            c = commit(wt, env, subject(pk.facts(r["address"])["name"], r["address"], a, "put right after the batch's check"))
            r["commits"] += [c] if c else []


def fetch(wt):
    sh("git", "-c", "credential.helper=", "-c", "credential.helper=!gh auth git-credential", "fetch", "-q", "origin", "master", cwd=wt)
    return sh("git", "rev-parse", "origin/master", cwd=wt)[1].strip()


def unmerged(wt):
    return sh("git", "diff", "--name-only", "--diff-filter=U", cwd=wt)[1].split()


MARKER = re.compile(r"^(<<<<<<<|\|\|\|\|\|\|\||=======|>>>>>>>)( |$)", re.M)


def marked(path):
    """Whether a file still holds a conflict's markers."""
    if not os.path.exists(path):
        return False
    with open(path, encoding="utf-8", errors="replace") as f:
        return bool(MARKER.search(f.read()))


def onto_master(wt, env, groups, model, log):
    """The batch brought onto master as it now stands, before its one check (the overseer, 2026-11-14: of the day's 11
    skipped port commits, 9 met a change master gained while their batch ran, found only by the train after the porter's
    session had ended). The batch's commits are picked one by one onto origin/master, as the train picks them, under
    diff3: a conflict where both sides only added is kept whole (resolve_appends.py); any other goes, whole, to the
    session that wrote the commit, which resolves it in place; one still unresolved, or with no session to ask, drops
    the commit and fails its function with the conflict as its why. A pick that changes nothing is already on master and
    is dropped. `groups` are the batch's results by address (A's and the judge's, the ones whose commits are on `wt`):
    each one's commits are read again, in their new ids. The new base, which the check and the batch's commit list
    then go from; None when the run is stopping (nothing is changed then)."""
    owner = {c: r for g in groups for r in g.values() for c in r.get("commits") or []}
    end = head(wt)
    new_base = fetch(wt)
    # The batch's own commits: it began on master with its file's last batch landed or dropped, and carries no
    # predecessor's (one master has in another form is dropped by its empty pick).
    olds = sh("git", "rev-list", "--reverse", new_base + ".." + end, cwd=wt)[1].split()
    sh("git", "checkout", "-q", "--detach", "-f", new_base, cwd=wt)
    new = {}
    for c in olds:
        rc, out = sh("git", "-c", "merge.conflictStyle=diff3", "-c", "core.autocrlf=true", "cherry-pick", c, cwd=wt)
        if rc:
            files = unmerged(wt)
            r = owner.get(c)
            # A pick that never began (no CHERRY_PICK_HEAD: a missing object, a worktree it would overwrite) is no empty
            # pick: it fails its function and drops the commit, as gate.sh's train guards the same way.
            if sh("git", "rev-parse", "-q", "--verify", "CHERRY_PICK_HEAD", cwd=wt)[0] != 0:
                new[c] = None
                if r:
                    last = (out.strip().splitlines() or ["(no output)"])[-1]
                    r["failed"] = "its commit %s could not be picked onto master: %s" % (c[:8], last)
                continue
            if not files and sh("git", "diff", "--cached", "--quiet", cwd=wt)[0] == 0:
                sh("git", "cherry-pick", "--skip", cwd=wt)  # already on master in another form
                new[c] = None
                continue
            ok = files and sh(sys.executable, os.path.join(HERE, "resolve_appends.py"), *files, cwd=wt)[0] == 0
            if not ok and r and r.get("session") and not STOP:
                subj = sh("git", "log", "-1", "--format=%s", c, cwd=wt)[1].strip()
                ask(STAGES["rebase"].format(subject=subj, files=" ".join(files)), wt, env, r.get("model", model),
                    os.path.join(r["folder"], "%s.rebase.jsonl" % r["slot"]), r["session"])
                ok = not STOP and not any(marked(os.path.join(wt, f)) for f in files)
            if not ok:
                sh("git", "cherry-pick", "--abort", cwd=wt)
                if STOP:  # the batch is put back as it was: the same command goes on from its saved head
                    sh("git", "checkout", "-q", "--detach", "-f", end, cwd=wt)
                    return None
                new[c] = None
                if r:
                    r["failed"] = "its commit %s conflicts with master in %s, and was not resolved" % (c[:8], " ".join(files))
                continue
            # Everything the resolution changed is the resolution's: an edit beside the conflict (a call site of what master
            # renamed) lands in the commit, or the next pick cannot begin. As commit() does, only crates and dev: a
            # scratch file elsewhere is thrown away.
            sh("git", "add", "-A", "--", *[p for p in ("crates", "dev") if os.path.isdir(os.path.join(wt, p))], *files, cwd=wt)
            sh("git", "checkout", "-q", "--", ".", cwd=wt)
            sh("git", "clean", "-fdq", cwd=wt)
            if sh("git", "-c", "core.editor=true", "cherry-pick", "--continue", cwd=wt)[0] != 0:
                sh("git", "cherry-pick", "--skip", cwd=wt)  # resolved to nothing: master holds it already
                new[c] = None
                continue
        elif sh("git", "diff", "--quiet", "HEAD~1", "HEAD", cwd=wt)[0] == 0:  # picked, but empty in effect
            sh("git", "reset", "-q", "--hard", "HEAD~1", cwd=wt)
            new[c] = None
            continue
        new[c] = head(wt)
    for g in groups:
        for r in g.values():
            # One not among the picked is on master already (it landed): its id stands.
            r["commits"] = [new.get(c, c) for c in r.get("commits") or [] if new.get(c, c)]
    with open(log + ".rebase.txt", "w", encoding="utf-8") as f:
        f.write("onto %s\n%s\n" % (new_base, "\n".join("%s -> %s" % (c, new[c] or "dropped") for c in olds)))
    return new_base


STATE_LOCK = threading.Lock()


def save(st):
    """A pair's state written down, whole, each time a step of its batch finishes: what a stopped run goes on from."""
    with STATE_LOCK:
        with open(st["path"] + ".tmp", "w", encoding="utf-8") as f:
            json.dump({k: v for k, v in st.items() if k != "path"}, f, indent=1)
        os.replace(st["path"] + ".tmp", st["path"])


NEXT = """Your next function is in the same Rust file as the last: you know this code. The same stages, the same rules.

"""


def home_file(addr, repo):
    """The Rust file that stands for an exe function: the one that cites it on the most lines, files of tests aside
    unless no other cites it, or None when it is not ported. The first file to cite it was often a neighbour's doc
    (0x0047DAC0's was interface.rs, its code in interface/functions.rs, so two batches changed that file at once and
    the gate skipped three commits). Over 185 ports whose function was cited beforehand, all the code a port changed
    lay in this file for 112, in the first citing file for 92; no rule of one file holds the rest."""
    hits = sh("git", "grep", "-c", "-I", "-i", "-E", "0x0*%X([^0-9A-Za-z_]|$)" % int(addr, 16), "--", "crates", cwd=repo)[1].split()
    counts = [(path, int(n)) for path, n in (h.rsplit(":", 1) for h in hits)]
    code = [c for c in counts if not re.search(r"(^|/)tests\.rs$|/tests/", c[0])]
    return max(code or counts, key=lambda c: c[1])[0] if counts else None


def agent_batch(addrs, name, model, st):
    """One agent's slot taken through a batch: each function's stages in turn. Each finished function is saved, and a
    slot that had begun goes on from its last commit. Nothing is settled here: B's work never lands and A's is checked
    once, after the judge, with the judge's (run_batch); settling each slot first was two of every three batch checks."""
    with STATE_LOCK:
        mine = st["slots"].setdefault(name, {"head": None, "results": {}})
    wt, env = slot(name, mine["head"] or st["base"])
    last = None  # the function before, when it was in the same Rust file: its session is kept, with what it has read
    for addr in addrs:
        if STOP:
            return wt, env, mine["results"]
        if addr in mine["results"]:
            continue
        folder = os.path.join(RECORDS, addr)
        os.makedirs(folder, exist_ok=True)
        same = last if last and last["file"] and last["file"] == home_file(addr, wt) else None
        intro = (NEXT if same else BRIEF.format(code=CODE)) + pk.packet(addr, wt) + "\n"
        r = dict(stages(addr, wt, env, model, intro, folder, name, same and same["session"], same["total"] if same else 0.0),
                 address=addr, file=home_file(addr, wt), model=model)
        last = r
        if STOP:  # the limit cut this function short: it is done again
            sh("git", "reset", "-q", "--hard", mine["head"] or st["base"], cwd=wt)
            return wt, env, mine["results"]
        with STATE_LOCK:
            mine["results"][addr] = r
            mine["head"] = head(wt)
        save(st)
    return wt, env, mine["results"]


EQUIVALENT = json.dumps({"type": "object", "additionalProperties": False, "required": ["equivalent", "differences", "keep"],
                         "properties": {"equivalent": {"type": "boolean"},
                                        "differences": {"type": "array", "items": {
                                            "type": "object", "additionalProperties": False, "required": ["what", "exe", "right"],
                                            "properties": {"what": {"type": "string"}, "exe": {"type": "string"},
                                                           "right": {"type": "string", "enum": ["A", "B", "neither"]}}}},
                                        "keep": {"type": "string", "enum": ["A", "B", "neither"]}}})
COMPARE = """Two agents ported the exe function below into Paragon (Rust), independently, each from the function's code.
Decide whether their two outcomes are equivalent: the same behaviour of Paragon for everything the function promises its
callers, whatever the names and the shape of the code. A difference in what they left as incidental counts when it
changes behaviour.

Where they differ in behaviour, do the third reading yourself: read the exe function's own code below, which is the
reference, and settle each difference from it. For each, say what differs (`what`), what the exe does there with the
instruction's address (`exe`), and which agent has it right (`right`: A, B or neither). Then `keep`: the agent whose
whole outcome stands as it is by your reading, or `neither` when both need changing. When they are equivalent, `keep`
is A. Change no file. `{code} <0xADDRESS>` prints the code of any other exe function you need.

## Agent A
Contract: {ca}
Left as incidental: {la}
```diff
{a}
```

## Agent B
Contract: {cb}
Left as incidental: {lb}
```diff
{b}
```

"""


def compare(addrs, k, judge, st, until):
    """The functions of a batch whose two outcomes differ, by address, with why, in st["why"]. A function is compared as
    soon as both agents have finished it, while they work on the next (this runs beside them until `until` is set, then
    once more for what is left). Nothing to ask where an agent failed or could not (they differ); otherwise the stronger
    agent reads both changes and both contracts against the function's code and says, also where neither changed code.
    A function whose commits changed after its comparison (the batch's check sent it back), or that the check has since
    marked failed, is compared again: one found equivalent and then failed by the check was recorded `failed` with its
    commit left in the batch, and its test took the batch down in the train (0x00549140).
    The comparing agent only reads: it runs in A's worktree with its own environment."""
    wa, wb = SLOTS + "a%d" % k, SLOTS + "b%d" % k
    env = dict(os.environ)
    one = set(st.get("one") or [])
    while not STOP:
        last = until.is_set()
        ra, rb = (st["slots"].get(n + str(k), {}).get("results", {}) for n in "ab")
        for addr in addrs:
            x, y = ra.get(addr), rb.get(addr)
            seen = st["why"].get(addr)
            failed = [bool(r and r["failed"]) for r in (x, y)]
            ready = x and (y or addr in one)
            if STOP or not (ready or last) or (seen and seen["commits"] == [(r or {}).get("commits") for r in (x, y)]
                                               and seen.get("failed", [False, False]) == failed):
                continue
            w = {"commits": [list((r or {}).get("commits") or []) if r else None for r in (x, y)], "failed": failed}
            if addr in one:  # one reading: the judge only where it failed, could not, or changed code
                if not x or x["failed"] or x["answer"]["verdict"] == "cannot":
                    w.update(differs=True, why="the one reading's work fails the check, or it answered cannot: %s" % (
                        "%s %s" % (x["answer"]["verdict"], x["failed"] or x["answer"]["summary"]) if x else "nothing"))
                elif code_changed(wa, x):
                    w.update(differs=True, why="audited with one reading, and it changed code: the judge reviews the change")
                else:
                    w.update(differs=False, keep="A", why="audited with one reading; it changed tests only, or nothing")
            elif not x or not y or x["failed"] or y["failed"] or "cannot" in (x["answer"]["verdict"], y["answer"]["verdict"]):
                w.update(differs=True, why="an agent's work fails the check, or an agent answered cannot:\nA: %s\nB: %s" % tuple(
                    "%s %s" % (r["answer"]["verdict"], r["failed"] or r["answer"]["summary"]) if r else "nothing" for r in (x, y)))
            else:  # always asked, also where neither changed code: one agent's contract can hold what the other missed
                folder = os.path.join(RECORDS, addr, "judge")
                os.makedirs(folder, exist_ok=True)
                ans, cost, _, _, session = ask(
                    COMPARE.format(code=CODE, a=diff_of(wa, x)[:40000] or "(no change)", b=diff_of(wb, y)[:40000] or "(no change)",
                                   ca=json.dumps(x["answer"]["contract"]), cb=json.dumps(y["answer"]["contract"]),
                                   la=json.dumps(x["answer"]["left"]), lb=json.dumps(y["answer"]["left"])) + pk.packet(addr, wa),
                    wa, env, judge, os.path.join(folder, "compare.jsonl"), schema=EQUIVALENT)
                if STOP:
                    continue
                diffs = ans.get("differences") or []
                # The comparator's own reading decides. Where A's outcome stands by it, nothing is redone.
                w.update(equivalent=bool(ans.get("equivalent")), keep=ans.get("keep") or "neither", session=session, cost=cost,
                         differs=not ans.get("equivalent") and ans.get("keep") != "A",
                         why="\n".join(d if isinstance(d, str) else "%s | the exe: %s | right: %s" % (d["what"], d["exe"], d["right"]) for d in diffs))
            with STATE_LOCK:
                st["why"][addr] = w
            save(st)
        if last:
            return
        until.wait(5)


def pair_path(k):
    return os.path.join(RECORDS, "pair-%d.json" % k)


# The pairs at work, read between batches from a file beside the queue, so the count changes without a restart (the
# 6-to-9 change of 2026-11-14 restarted the run and redid six agent calls in flight). `--pairs` is the start value,
# written there when the file is missing. A pair above the count finishes its batch and takes no other.
PAIRS_FILE = os.path.join(os.path.dirname(GATE_QUEUE), "port-pairs.txt")
JUDGE_FILE = os.path.join(os.path.dirname(GATE_QUEUE), "port-judge.txt")  # the judge's model[:effort], when set
MAX_PAIRS = 16  # the pool's threads: the most pairs the file may ask for
WAIT_LANDING = 60  # seconds the run waits, when every batch left is held, for a file's last batch to land or drop


def pairs_now(start):
    """The pair count the file holds (written with `start` when missing or unreadable), at most MAX_PAIRS."""
    try:
        return max(1, min(MAX_PAIRS, int(open(PAIRS_FILE, encoding="utf-8").read().strip())))
    except (OSError, ValueError):
        with open(PAIRS_FILE, "w", encoding="utf-8") as f:
            f.write("%d\n" % start)
        return max(1, min(MAX_PAIRS, start))


def write_record(st, addr, wa, ra, rb, final):
    """A function's record, written as soon as its outcome is known."""
    judged = st["judged"].get(addr)
    w = st["why"][addr]
    outcome = ("failed" if final["failed"] else "cannot" if final["answer"]["verdict"] == "cannot" else
               "changed" if final["commits"] or ra[addr]["commits"] else "same")
    agents = [r for r in (ra.get(addr), rb.get(addr), judged) if r]
    single = addr in (st.get("one") or [])
    rec = {"address": addr, "batch": st["batch"], "outcome": outcome, "readings": 1 if single else 2, "code_changed": any(code_changed(wa, r) for r in (ra[addr], judged) if r),
           "agreed": None if single else w.get("equivalent", not w["differs"]), "kept": w.get("keep", None if w["differs"] else "A"), "why": w["why"],
           "cost": round(sum(r["cost"] for r in agents) + (w.get("cost", 0) if not judged else 0), 2),  # the judge's session holds the comparison's
           "minutes": round(sum(r["minutes"] for r in agents), 1),
           "agents": [{x: r[x] for x in ("slot", "answer", "failed", "cost", "turns", "minutes", "sent_back", "commits")} for r in agents]}
    with open(os.path.join(RECORDS, addr, "record.json"), "w", encoding="utf-8") as f:
        json.dump(rec, f, indent=1)
    print("%s %-8s agreed=%s %.1f agent-min $%.2f" % (addr, outcome, rec["agreed"], rec["minutes"], rec["cost"]), flush=True)
    return outcome


def run_batch(addrs, k, model, judge, start):
    """A pair's batch, begun at the commit `start`, each step saved as it finishes (pair-<k>.json), so that a run stopped
    by a limit, a crash or a reboot goes on from the last finished function, comparison or judgement (a saved batch
    keeps the commit it began at). Its name, which the batch that follows it in its files waits on until a train has
    landed or dropped it; None when it is stopped or held."""
    path = pair_path(k)
    st = json.load(open(path, encoding="utf-8")) if os.path.exists(path) else {
        # The process id too: two runs begun in the same second took each other's branch.
        "batch": "b%d-%s-%d" % (k, time.strftime("%m%d-%H%M%S"), os.getpid()), "base": start, "functions": addrs, "slots": {}, "why": {}, "judged": {},
        "judged_settled": False, "began": time.time(), "one": audited(addrs)}
    st["path"] = path
    save(st)
    ported = threading.Event()
    with concurrent.futures.ThreadPoolExecutor(3) as pool:
        comparing = pool.submit(compare, addrs, k, judge, st, ported)  # each function as soon as both agents have done it
        try:
            # B reads only the functions not yet ported; a batch of audits alone takes no second slot.
            two = [x for x in addrs if x not in (st.get("one") or [])]
            fa = pool.submit(agent_batch, addrs, "a" + str(k), model, st)
            fb = pool.submit(agent_batch, two, "b" + str(k), model, st) if two else None
            a, b = fa.result(), (fb.result() if fb else (None, None, {}))
        finally:
            # Also when an agent's thread raised: the comparison ends on this, and the pool waits for the comparison.
            # Without it two pairs hung for two hours, silent, on an exception in packet.py that was never printed.
            ported.set()
        comparing.result()
    (wa, ea, ra), (wb, _, rb) = a, b
    for addr in addrs:  # the stronger agent redoes what differs, on A's worktree as the batch left it, in its comparison's session
        w = st["why"].get(addr)
        if STOP or not w or not w["differs"] or addr in st["judged"]:
            continue
        folder = os.path.join(RECORDS, addr, "judge")
        os.makedirs(folder, exist_ok=True)
        x, y = ra.get(addr), rb.get(addr)
        # The brief always: the comparison's session has the function's code, but was never told how to type-check.
        if addr in (st.get("one") or []):
            intro = BRIEF.format(code=CODE) + JUDGE_ONE.format(
                a=diff_of(wa, x)[:40000] if x else "", why=w["why"], ua=(x["answer"]["left"] if x else "") or "nothing")
        else:
            intro = BRIEF.format(code=CODE) + JUDGE.format(
                a=diff_of(wa, x)[:40000] if x else "", b=diff_of(wb, y)[:40000] if y else "", why=w["why"],
                ua=(x["answer"]["left"] if x else "") or "nothing", ub=(y["answer"]["left"] if y else "") or "nothing")
        intro += ("" if w.get("session") else pk.packet(addr, wa)) + "\n"
        r = dict(stages(addr, wa, ea, judge, intro, folder, "a%d" % k, w.get("session")), address=addr, model=judge)
        if STOP:
            sh("git", "reset", "-q", "--hard", st["slots"]["a%d" % k]["head"], cwd=wa)
            break
        with STATE_LOCK:
            st["judged"][addr] = r
            st["slots"]["a%d" % k]["head"] = head(wa)
        save(st)
    # The batch's one settle, over what lands: A's results where the two agreed, and the judge's where they differed.
    final = {addr: st["judged"].get(addr) or ra.get(addr) for addr in addrs if st["judged"].get(addr) or ra.get(addr)}
    if not STOP and not st["judged_settled"]:
        # Onto master as it now stands, then the one check on what the train will pick (onto_master).
        new_base = onto_master(wa, ea, [ra, st["judged"]], model, os.path.join(RECORDS, st["batch"]))
        if new_base:
            with STATE_LOCK:
                st["base"] = new_base
                st["slots"]["a%d" % k]["head"] = head(wa)
            save(st)
    if not STOP and not st["judged_settled"]:
        settle(wa, ea, final, model, os.path.join(RECORDS, st["batch"]), st["base"])
        if not STOP:
            st["slots"]["a%d" % k]["head"] = head(wa)
            st["judged_settled"] = True
            save(st)
    if STOP:
        return  # the state is saved: the same command goes on from here
    held = None
    for addr, r in final.items():
        if addr not in st["judged"] and os.path.exists(os.path.join(RECORDS, addr, "record.json")):
            continue  # recorded by a run before this one
        outcome = write_record(st, addr, wa, ra, rb, r)
        if outcome in ("failed", "cannot"):  # what was committed for it leaves the batch
            judged = st["judged"].get(addr)
            for c in reversed((judged["commits"] if judged else []) + (ra[addr]["commits"] if addr in ra else [])):
                if sh("git", "revert", "--no-edit", c, cwd=wa)[0] != 0:
                    sh("git", "revert", "--abort", cwd=wa)
                    held = "the commits of %s, which %s, do not revert cleanly" % (addr, outcome)
    commits = sh("git", "rev-list", "--reverse", st["base"] + "..HEAD", cwd=wa)[1].split()
    if commits:
        sh("git", "branch", "-f", "port/" + st["batch"], "HEAD", cwd=wa)
    if held:
        release_held(st["batch"], addrs)
    else:
        retry_failed(st["batch"], addrs)
    minutes = round((time.time() - st["began"]) / 60, 1)
    with open(os.path.join(RECORDS, st["batch"] + ".batch.json"), "w", encoding="utf-8") as f:
        json.dump({"batch": st["batch"], "functions": addrs, "commits": commits, "held": held, "minutes": minutes}, f, indent=1)
    os.remove(path)
    print("batch %s: %d functions, %d commits, %.1f min%s" % (st["batch"], len(addrs), len(commits), minutes, ", HELD: " + held if held else ""), flush=True)
    return None if held else st["batch"]


def record(addr):
    p = os.path.join(RECORDS, "0x%08X" % int(addr, 16), "record.json")
    return json.load(open(p, encoding="utf-8")) if os.path.exists(p) else None


def cmd_list(a):
    subs = set(a.subsystem.split(",")) if a.subsystem else None
    rows, skip = [], decided()
    for r in csv.DictReader(open(os.path.join(REPO, "dev", "exe_ledger.csv"), encoding="utf-8")):
        if (r["state"] in ("cited", "ported", "read", "unread") and (not subs or r["subsystem"] in subs)
                and not record(r["gog"]) and int(r["gog"], 16) not in skip):
            f = pk.facts(r["gog"])
            if f:
                rows.append((len(f.get("callers") or []), "0x%08X" % int(r["gog"], 16), r["subsystem"], r["state"], f.get("instructions"), r["name"]))
    rows.sort(reverse=True)
    for row in rows[:a.limit]:
        print("%4d callers  %s %-12s %-7s %4s ins  %s" % row)
    print("%d functions to port or audit" % len(rows))


TRAIN = re.compile(r"^train \[([^\]]*)\]: (NOT PUSHED|PUSHED)(.*)$", re.M)


def train_outcome(runner, name):
    """What the trains made of the queue line `name`, read from the gate runner's log: ("dropped", []) where a train took
    it off the queue as its failing batch; ("landed", skipped) where a train that pushed carried it, with the commits
    that train SKIPPED; (None, []) while neither (still queued, or in a train being bisected). drive.py reads the same."""
    for line in runner.splitlines():
        if "failing batch:" in line and name in line.split("failing batch:", 1)[1].split():
            return "dropped", []
    for m in TRAIN.finditer(runner):
        if m.group(2) == "PUSHED" and name in m.group(1).split():
            return "landed", re.findall(r"SKIPPED ([0-9a-f]{7,40})", m.group(3))
    return None, []


def held_commits(rec):
    """Every commit a function's record holds: its own and each agent's."""
    return set(rec.get("commits") or []) | {c for g in rec.get("agents") or [] for c in g.get("commits") or []}


def release_held(batch, addrs):
    """A held batch is never queued, so nothing it did lands: each of its functions' records (its own, not one an
    earlier run wrote) is set aside, and the function is listed again. Left recorded, the work counted as done; on
    2026-11-14 two batches resumed onto a moved master were held so, eleven functions with them."""
    for addr in addrs:
        r = record(addr)
        if r and r.get("batch") == batch:
            set_aside(addr, "held")


def retry_failed(batch, addrs):
    """A function of `batch` that failed (its work reverted, so it is not audited) is listed again once: its record set
    aside as record.failed.json. One that failed before keeps its failed record, for the keeper to read. Set aside by
    hand seven times on 2026-11-14/15, each time a fresh attempt the right next step."""
    for addr in addrs:
        r = record(addr)
        if r and r.get("batch") == batch and r.get("outcome") == "failed":
            if not os.path.exists(os.path.join(RECORDS, addr, "record.failed.json")):
                set_aside(addr, "failed")


def set_aside(addr, why):
    """A function's record moved out of the way (record.<why>.json), so `port.py list` lists it again and a run audits it
    afresh: what a train dropped or skipped did not land, and counted as done it would be lost."""
    p = os.path.join(RECORDS, addr, "record.json")
    if os.path.exists(p):
        os.replace(p, os.path.join(RECORDS, addr, "record.%s.json" % why))


def landings(runner=None):
    """Each queued batch the trains have settled, settled in its record: a batch taken off the queue as a train's failing
    batch has each of its functions whose record names it set aside; one a train pushed has the function set aside whose
    record holds a commit that train SKIPPED (a skipped hash in no record of the batch is a carried copy, ignored).
    Batches queued before this check (no `queued_at`) are left as they are. Done by hand all of 2026-11-14, where a
    dropped batch counted as audited (the overseer)."""
    if runner is None:
        runner = open(RUNNER_LOG, encoding="utf-8", errors="replace").read() if os.path.exists(RUNNER_LOG) else ""
    for name in os.listdir(RECORDS) if os.path.isdir(RECORDS) else []:
        if not name.endswith(".batch.json"):
            continue
        p = os.path.join(RECORDS, name)
        b = json.load(open(p, encoding="utf-8"))
        if not b.get("queued_at") or b.get("result"):
            continue
        state, skipped = train_outcome(runner, b["batch"])
        if not state:
            continue
        aside = []
        for x in b["functions"]:
            r = record(x)
            if not r:
                continue
            if state == "dropped" and r.get("batch") == b["batch"]:
                aside.append(x)
            elif state == "landed" and any(c.startswith(s) or s.startswith(c) for c in held_commits(r) for s in skipped):
                aside.append(x)
        for x in aside:
            set_aside(x, "train-" + state)
        b.update(result=state, set_aside=aside)
        with open(p + ".tmp", "w", encoding="utf-8") as f:
            json.dump(b, f, indent=1)
        os.replace(p + ".tmp", p)


def settled(name):
    """Whether the batch `name` is done with: its train landed or dropped it, or it holds nothing to land (no commits, or
    held). A file's next batch waits for this, so it begins on master with its predecessor's work there or gone."""
    p = os.path.join(RECORDS, name + ".batch.json")
    if not os.path.exists(p):
        return False
    b = json.load(open(p, encoding="utf-8"))
    return bool(b.get("result") or b.get("held") or not b.get("commits"))


def master_now():
    """origin/master as it is now, fetched: where a new batch begins."""
    sh("git", "-C", REPO, "-c", "credential.helper=", "-c", "credential.helper=!gh auth git-credential", "fetch", "-q", "origin", "master")
    return sh("git", "-C", REPO, "rev-parse", "origin/master")[1].strip()


def take(batches, held, files):
    """The next batch to begin, taken off `batches`; None when every batch left has a Rust file `held`: one a running
    batch works in, or one whose last batch has not landed or been dropped yet. A file's next batch so waits for the one
    before to be done with, and begins on master as it then is, not on its predecessor's end with its unlanded commits
    carried (one failing app test, carried by two followers, cost three batches on 2026-11-14; the overseer)."""
    for b in batches:
        if not files(b) & held:
            batches.remove(b)
            return b
    return None


def judge_now(given):
    """The judge the run takes: JUDGE_FILE's model[:effort] when it holds one, else `given`. A file, so a keeper's
    restart keeps it (Fable ran out on 2026-11-14 and the judge became Opus at xhigh)."""
    try:
        return open(JUDGE_FILE, encoding="utf-8").read().strip() or given
    except OSError:
        return given


def cmd_run(a):
    a.judge = judge_now(a.judge)
    sh("git", "-C", REPO, "-c", "credential.helper=", "-c", "credential.helper=!gh auth git-credential", "fetch", "-q", "origin", "master")
    # A pair with a saved state goes on with its own batch, from the commit that batch began at; the rest of the
    # functions (those with no record and in no saved batch) are batched afresh.
    os.makedirs(RECORDS, exist_ok=True)
    begun = {k: json.load(open(pair_path(k), encoding="utf-8")) for k in range(1, MAX_PAIRS + 1) if os.path.exists(pair_path(k))}
    base()
    home = {}

    def files(addrs):
        """The Rust files a batch's functions stand in."""
        home.update((x, home_file(x, REPO)) for x in addrs if x not in home)
        return {home[x] for x in addrs} - {None}

    held = {f for st in begun.values() for f in st["functions"]}
    skip = decided()
    todo = [x for x in ("0x%08X" % int(x, 16) for x in a.addr) if not record(x) and x not in held and int(x, 16) not in skip]
    files(todo)
    # Functions of one Rust file together (an agent keeps what it read), the files in the order the run was given them:
    # a file goes where its first function stands in the list. Sorted by path alone, the run's priority (AI first, the
    # gameplay before the interface) was lost to the alphabet, and 180 of 196 AI functions waited behind Game's files.
    given = {x: i for i, x in enumerate(todo)}
    first = {}
    for x in todo:
        first.setdefault(home[x] or x, given[x])
    todo.sort(key=lambda x: (first[home[x] or x], home[x] or "", x))
    # A batch is whole files where they fit; a file with more functions than a batch holds is cut into batches of its
    # own. So no batch holds parts of two files that each go on in another batch, and a batch follows one batch at most.
    batches = []
    for _, group in itertools.groupby(todo, key=lambda x: home[x] or x):
        group = list(group)
        for piece in (group[i:i + a.batch] for i in range(0, len(group), a.batch)):
            if batches and len(batches[-1]) + len(piece) <= a.batch:
                batches[-1] += piece
            else:
                batches.append(piece)
    with concurrent.futures.ThreadPoolExecutor(MAX_PAIRS) as pool:
        free = []
        running, broke, last = {}, [], {}  # last: a file's last finished batch, until it has landed or been dropped
        while batches or begun or running:
            landings()
            last = {f: name for f, name in last.items() if not settled(name)}
            spent = sum((record(x) or {}).get("cost", 0) for x in a.addr)
            if a.budget and spent >= a.budget and not STOP:
                STOP.append("the budget of $%.0f is spent ($%.2f)" % (a.budget, spent))
            if STOP:
                batches, begun = [], {}
            # The count read again: new pairs join the free ones; a free pair above it takes no new batch, but a saved
            # batch of its own still goes on.
            n = pairs_now(a.pairs)
            at_work = {k for k, _ in running.values()}
            free += [k for k in range(1, n + 1) if k not in free and k not in at_work]
            free += [k for k in begun if k not in free and k not in at_work]
            for k in sorted(free):
                if k in begun:
                    addrs, start = begun.pop(k)["functions"], None  # its saved state has where it began
                elif k > n:
                    continue
                elif not any(j in begun for j in free):
                    addrs = take(batches, set(last).union(*(fs for _, fs in running.values())), files)
                    if not addrs:
                        break
                    start = master_now()
                else:
                    continue
                free.remove(k)
                running[pool.submit(run_batch, addrs, k, a.model, a.judge, start)] = (k, files(addrs))
            if not running:
                if batches and last and not STOP:  # every batch left waits for a file's last batch to land or drop
                    time.sleep(WAIT_LANDING)
                    continue
                break
            # A minute at most, so a raised count starts its new pairs while every batch is still at work.
            done, _ = concurrent.futures.wait(running, timeout=60, return_when=concurrent.futures.FIRST_COMPLETED)
            for f in done:
                k, fs = running.pop(f)
                free.append(k)
                if f.exception():  # a batch that broke: said, and the run's exit code is 1 (its saved state stands)
                    import traceback
                    print("FAILED: " + "".join(traceback.format_exception(f.exception()))[-1500:], flush=True)
                    broke.append(f.exception())
                elif f.result():
                    last.update((x, f.result()) for x in fs)
    if STOP:
        print("STOPPED: %s; run the same command again to go on" % STOP[0])
    if broke:
        sys.exit(1)


def cmd_train(a):
    """Each finished batch not yet queued becomes one line of the gate's queue: its name and its commits. In the order
    they began (the name after the pair's number): a batch that follows another in its file is picked after it."""
    landings()
    n = 0
    for name in sorted(os.listdir(RECORDS), key=lambda f: f.split("-", 1)[-1]) if os.path.isdir(RECORDS) else []:
        p = os.path.join(RECORDS, name)
        if not name.endswith(".batch.json"):
            continue
        b = json.load(open(p, encoding="utf-8"))
        if b.get("queued") or b.get("held") or not b["commits"]:
            continue
        with open(GATE_QUEUE, "a", encoding="utf-8", newline="\n") as f:  # the queue is read by sh: no CR
            f.write("%s %s\n" % (b["batch"], " ".join(b["commits"])))
        b["queued"] = True
        b["queued_at"] = time.time()
        with open(p, "w", encoding="utf-8") as f:
            json.dump(b, f, indent=1)
        n += 1
    print("queued %d batches; `bash tools/chain/gate.sh train` gates them" % n)


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sp = ap.add_subparsers(dest="cmd", required=True)
    p = sp.add_parser("list"); p.add_argument("--subsystem"); p.add_argument("--limit", type=int, default=30)
    p = sp.add_parser("run"); p.add_argument("addr", nargs="+"); p.add_argument("--pairs", type=int, default=2)
    p.add_argument("--batch", type=int, default=5); p.add_argument("--model", default="opus"); p.add_argument("--judge", default="fable")
    p.add_argument("--budget", type=float)
    sp.add_parser("train")
    a = ap.parse_args()
    {"list": cmd_list, "run": cmd_run, "train": cmd_train}[a.cmd](a)


if __name__ == "__main__":
    main()
