"""rules.py <base> <patch>: whether a patch changes what counts as an error (principle 14 of the port-pipeline skill).

Only the keeper changes that, on a queue line named `rules-...`, which the gate runs alone with GATE_RULES=1 and does
not ask this script about. Anyone else's patch fails when it:
- touches the checks (tools/chain/lint.py, rules.py, gate.sh, train_pick.py) or a clippy.toml;
- changes a lints table of any Cargo.toml ([lints...] or [workspace.lints...]);
- adds an `#[allow(`/`#[expect(` attribute (or its `cfg_attr` form) whose text it does not also remove: code that
  moves carries its own with it, and a widened one is a new text.
Prints each reason and exits 1, or exits 0 silently. It guards against habit and against a worker acting on someone's
word; anyone who can queue can type the prefix."""
import re
import subprocess
import sys
from collections import Counter

CHECKS = ("tools/chain/lint.py", "tools/chain/rules.py", "tools/chain/gate.sh", "tools/chain/train_pick.py")
SUPPRESS = re.compile(r"#!?\[\s*(allow|expect)\s*\(|cfg_attr\s*\([^)]*\b(allow|expect)\s*\(")


def changed(patch):
    """The paths the patch touches, and its added and removed lines as (path, sign, text)."""
    paths, rows, cur = set(), [], None
    for raw in open(patch, encoding="utf-8", errors="replace"):
        raw = raw.rstrip("\n").rstrip("\r")
        if raw.startswith("diff --git "):
            cur = raw.split(" b/", 1)[-1]
            paths.add(cur)
        elif raw.startswith(("+++ ", "--- ", "@@", "index ")):
            continue
        elif cur and raw[:1] in "+-":
            rows.append((cur, raw[0], raw[1:]))
    return paths, rows


def lint_tables(text):
    """The lines of a Cargo.toml's lints tables, in order."""
    out, inside = [], False
    for line in (text or "").splitlines():
        s = line.strip()
        if s.startswith("["):
            inside = re.match(r"\[\s*(workspace\.)?lints\b", s) is not None
        if inside and s and not s.startswith("#"):
            out.append(s)
    return out


def show(rev, path):
    r = subprocess.run(["git", "show", "%s:%s" % (rev, path)], capture_output=True, text=True, encoding="utf-8",
                       errors="replace")
    return r.stdout if r.returncode == 0 else ""


def read(path):
    try:
        return open(path, encoding="utf-8").read()
    except OSError:
        return ""


def reasons(base, patch, before=show, after=read):
    paths, rows = changed(patch)
    out = ["touches %s" % p for p in sorted(paths) if p in CHECKS or p.endswith("clippy.toml")]
    out += ["changes the lints table of %s" % p for p in sorted(paths)
            if p.endswith("Cargo.toml") and lint_tables(before(base, p)) != lint_tables(after(p))]
    # By text, not count: `#[allow(a)]` widened to `#[allow(a, b)]` is one out and one in, and must still fail; moved
    # code cancels, its text being the same.
    lines = lambda sign: Counter(t.strip() for p, s, t in rows if s == sign and p.endswith(".rs") and SUPPRESS.search(t))
    new = lines("+") - lines("-")
    # Each with the file it is added in, so a train's blame finds the batch by its file and does not bisect (train 112512
    # built four times to find one batch's two dead allows).
    where = {}
    for p, s, t in rows:
        if s == "+" and p.endswith(".rs"):
            where.setdefault(t.strip(), p)
    out += ["adds %s in %s" % (t, where.get(t, "?")) for t in sorted(new.elements())]
    return out


if __name__ == "__main__":
    found = reasons(sys.argv[1], sys.argv[2])
    for r in found:
        print("rules: %s (only the keeper changes what counts as an error, on a rules- line)" % r)
    sys.exit(1 if found else 0)
