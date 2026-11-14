"""What the gate runner gates next, and which batch a failed train's errors name (gate.sh train).

  train_pick.py lane <pending>        the lines to gate now: an urgent line alone, else every tool-only line, else all
  train_pick.py blame <log> <tried>   the lines whose files the log's errors name, each file one line's alone, or nothing

A pending file holds "<line number> <name> <commit>..." per line. A line is tool-only when every commit touches only
tools/chain or .claude/skills: it needs no cargo build and cannot affect a code batch, so the tool-only lines go first,
together and apart from the code lines (train 102844: four proven port batches were rebuilt because one tool test
failed). An `urgent-*` line (a master repair, a pin
bump) goes first too. A failed train is put on the batches whose files the errors name; bisecting is for when no batch
is named, or two share a named file (2026-11-12: two trains bisected for 40 minutes each over one bad batch)."""
import os
import re
import subprocess
import sys

TOOL_PATHS = ("tools/chain/", ".claude/skills/")
ERROR_PATH = re.compile(r"(?:crates|native|tools|dev)[\\/][\w./\\-]+\.(?:rs|py|sh|cpp|h|csv|wesl)")


def files_of(commit):
    """The paths a commit touches, from the gate's worktree (empty when git doesn't know it)."""
    r = subprocess.run(["git", "-C", os.environ.get("GATE_WORKTREE", "."), "show", "--name-only", "--format=", commit],
                       capture_output=True, text=True)
    return [p for p in r.stdout.split() if p] if r.returncode == 0 else []


def lines(path):
    return [ln.split() for ln in open(path, encoding="utf-8") if ln.strip()]


def lane(rows, files=files_of):
    """The rows to gate now: the first urgent row alone; else the keeper's `rules-` rows together and alone, so the
    GATE_RULES they are gated with covers no other line (principle 14); else every tool-only row together, as one train
    (three tools commits queued minutes apart ran as three trains, 2026-11-14); else every row."""
    for row in rows:
        if row[1].startswith("urgent-"):
            return [row]
    rules = [row for row in rows if row[1].startswith("rules-")]
    if rules:
        return rules

    def tool_only(row):
        paths = [p for c in row[2:] for p in files(c)]
        return bool(paths) and all(p.startswith(TOOL_PATHS) for p in paths)

    return [row for row in rows if tool_only(row)] or rows


def tests_of(commit):
    """The names of the fns a commit adds, from the gate's worktree: its tests among them."""
    r = subprocess.run(["git", "-C", os.environ.get("GATE_WORKTREE", "."), "show", "--format=", "-U0", commit],
                       capture_output=True, text=True, encoding="utf-8", errors="replace")
    return set(re.findall(r"^\+\s*(?:pub(?:\([^)]*\))? +)?fn (\w+)", r.stdout, re.M)) if r.returncode == 0 else set()


def blame(log_text, rows, files=files_of, tests=tests_of):
    """The rows a failed train is put on, or none (the bisect's to find). Where tests failed and each failing test was
    added by one row of the train, those rows: three batches each failed a test of its own in train 041128, and for want
    of a single name the train was bisected. Otherwise the rows whose commits touch a file the errors name, where each
    such file is one row's alone. The errors are what follows the first FAIL: the picking before it names files too (a
    skipped commit's conflict, the tools a train changes), and train 173242, where one test failed, read those as
    errors and blamed no batch."""
    errors = log_text[max(log_text.find("\nFAIL "), 0):]
    failed = {name.split("::")[-1] for name in re.findall(r"^test (\S+) \.\.\. FAILED", errors, re.M)}
    added = [(row, failed & {t for c in row[2:] for t in tests(c)}) for row in rows] if failed else []
    if failed and all(sum(t in mine for _, mine in added) == 1 for t in failed):
        return [row for row, mine in added if mine]
    named = {p.replace("\\", "/") for p in ERROR_PATH.findall(errors)}
    touched = [(row, named & {p for c in row[2:] for p in files(c)}) for row in rows]
    shared = any(a & b for i, (_, a) in enumerate(touched) for _, b in touched[i + 1:])
    return [] if shared else [row for row, hit in touched if hit]


if __name__ == "__main__":
    # The runner cuts these lines with `cut`: a Windows line ending would stay on each line's last commit, which git then
    # cannot resolve (trains 121301 to 124800 lost the last commit of every line that way).
    sys.stdout.reconfigure(newline="\n")
    if sys.argv[1] == "lane":
        print("\n".join(" ".join(r) for r in lane(lines(sys.argv[2]))))
    elif sys.argv[1] == "blame":
        for row in blame(open(sys.argv[2], encoding="utf-8", errors="replace").read(), lines(sys.argv[3])):
            print(" ".join(row))
