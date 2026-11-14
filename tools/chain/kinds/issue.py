"""issue.py gather <n> | record <n> <result.json>: the issue kind's two ends (.claude/skills/issue-pipeline/SKILL.md).

gather prints the issue's input for its agent: a first line `files: ...` (the repository's files the issue names, as
they stand on origin/master), then the issue (title, state, labels, body, every comment), then the commits whose
changes mention the issue's key terms (its backticked names, `git log -S`).

record posts an item's outcome (the driver's result.json: verdict, summary, question, commit, checks) as a comment on
the issue, and closes it when the verdict is `fixed` or `close`; `user` leaves it open. The comment's body is written
to a file and passed through the PII guard before it is posted: nothing personal goes out, here as at the gate."""
import json
import os
import re
import subprocess
import sys

REPO = os.environ.get("PARAGON_REPO") or os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
PII_GUARD = os.path.join(os.path.expanduser("~"), ".claude", "hooks", "pii_guard.py")  # gate.sh's checks() runs the same
PATH = re.compile(r"(?:crates|tools|native|dev|\.claude)/[\w./-]*\w")
TERM = re.compile(r"`([A-Za-z_][\w:]{3,})`")
TERMS = 5  # the key terms looked up in the history, at most
HITS = 5  # commits listed per term


def sh(*cmd, cwd=REPO):
    p = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=300)
    return p.returncode, (p.stdout or "") + (p.stderr or "")


def issue(n):
    rc, out = sh("gh", "issue", "view", str(n), "--json", "number,title,state,labels,body,comments")
    if rc:
        sys.exit("gh issue view %s: %s" % (n, out.strip()))
    return json.loads(out)


def files_named(text):
    """The repository's files the text names (a path cut at a `:line`), in the order named, each once."""
    seen = []
    for p in PATH.findall(text):
        p = p.rstrip(".")
        if p not in seen and sh("git", "cat-file", "-e", "origin/master:" + p)[0] == 0:
            seen.append(p)
    return seen


def terms(text):
    out = []
    for t in TERM.findall(text):
        if t not in out and "/" not in t:
            out.append(t)
    return out[:TERMS]


def gather(n):
    i = issue(n)
    talk = [i["body"] or ""] + [c.get("body") or "" for c in i.get("comments") or []]
    text = "\n".join(talk)
    lines = ["files: " + " ".join(files_named(text)), "",
             "# Issue #%s: %s" % (i["number"], i["title"]),
             "State: %s. Labels: %s." % (i["state"], ", ".join(l["name"] for l in i.get("labels") or []) or "none"), "",
             i["body"] or "(no body)"]
    for c in i.get("comments") or []:
        lines += ["", "## Comment, %s" % c.get("createdAt", ""), "", c.get("body") or ""]
    hits = []
    for t in terms(i["title"] + "\n" + text):
        rc, out = sh("git", "log", "origin/master", "-S" + t, "--format=%h %as %s", "-n", str(HITS))
        if out.strip():
            hits += ["`%s`:" % t] + ["  " + l for l in out.strip().splitlines()]
    lines += ["", "# Commits that mention its key terms", ""] + (hits or ["(none)"])
    print("\n".join(lines))


def body(r):
    """The comment for an outcome."""
    if r["verdict"] == "fixed":
        checks = "".join("\n- " + c for c in r.get("checks") or [])
        return "**Fixed** in %s.\n\n%s\n\nChecks passed:%s\n" % (r["commit"], r["summary"], checks or " the gate's train.")
    if r["verdict"] == "close":
        return "**Closed:** %s\n" % r["summary"]
    if r["verdict"] == "keep":
        return "**Kept open:** %s\n" % r["summary"]
    return "**Needs a decision:** %s\n\n%s\n" % (r["question"], r["summary"])


VERIFY = "To verify in play:"  # a fixed issue whose summary says this stays open for the keeper to verify


def closes(r):
    """Whether an outcome closes its issue: a close, or a fix with nothing left to verify in play."""
    return r["verdict"] == "close" or (r["verdict"] == "fixed" and VERIFY not in r["summary"])


def record(n, result):
    r = json.load(open(result, encoding="utf-8"))
    path = os.path.join(os.path.dirname(os.path.abspath(result)), "comment.md")
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        f.write(body(r))
    rc, out = sh(sys.executable, PII_GUARD, "--check", path)
    if rc:
        sys.exit("the PII guard refused the comment (%s):\n%s" % (path, out))
    rc, out = sh("gh", "issue", "comment", str(n), "--body-file", path)
    if rc:
        sys.exit("gh issue comment %s: %s" % (n, out.strip()))
    print(out.strip())
    if closes(r):
        rc, closed = sh("gh", "issue", "close", str(n))
        if rc:
            sys.exit("gh issue close %s: %s" % (n, closed.strip()))
        print(closed.strip())


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    if len(sys.argv) == 3 and sys.argv[1] == "gather":
        gather(sys.argv[2])
    elif len(sys.argv) == 4 and sys.argv[1] == "record":
        record(sys.argv[2], sys.argv[3])
    else:
        sys.exit(__doc__)
