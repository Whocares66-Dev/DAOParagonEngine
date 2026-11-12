"""The READY record a porter's check leaves in its worktree (gate.sh check): the exe addresses the patch's added lines cite,
kept in `.gate-cited` from run to run, and the ones cited at an earlier check and cited no longer, written with the commit
and the result to `.gate-ready`. It records, it never fails a check: a porter who drops a citation to pass the readings
check is seen by whoever reads the record, with no reasons file to fill in.

Usage: gate_record.py <patch.diff> <worktree> <commit> <result>. Both files are git-ignored (the script adds them to the
worktree's info/exclude), so `git add -A` never takes them."""
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check_readings as cr  # noqa: E402

STATE, RECORD = ".gate-cited", ".gate-ready"
PATHS = ("crates/", "native/")  # where check_readings.py reads citations


def cited_in_patch(patch):
    """The exe addresses on the lines a unified diff adds under crates/ and native/."""
    out, under = set(), False
    for line in patch.splitlines():
        if line.startswith("+++ "):
            under = line.startswith("+++ b/") and line[6:].startswith(PATHS)
        elif line.startswith("+") and under:
            out |= cr.addrs_in(line[1:])
    return out


def functions_of(addrs):
    """address -> its function's entry, where the address library is readable; {} when it is not."""
    try:
        starts = cr.function_starts()
        return {a: f for a in addrs for f in cr.containing({a}, starts)}
    except (OSError, KeyError, ValueError):
        return {}


def exclude(worktree):
    path = subprocess.run(["git", "-C", worktree, "rev-parse", "--git-path", "info/exclude"], capture_output=True, text=True).stdout.strip()
    if not path:
        return
    path = path if os.path.isabs(path) else os.path.join(worktree, path)
    have = open(path, encoding="utf-8").read() if os.path.exists(path) else ""
    add = [n for n in (STATE, RECORD) if n not in have.split()]
    if add:
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "a", encoding="utf-8", newline="\n") as f:
            f.write(("" if have.endswith("\n") or not have else "\n") + "\n".join(add) + "\n")


def update(patch, worktree, commit, result):
    """Record this check: returns the text written to .gate-ready."""
    state_path, record_path = os.path.join(worktree, STATE), os.path.join(worktree, RECORD)
    now = sorted(cited_in_patch(patch))
    later = os.path.exists(record_path)  # a record from an earlier check: this is not the first run
    seen, missing_state = set(), False
    if os.path.exists(state_path):
        try:
            seen = set(json.load(open(state_path, encoding="utf-8")).get("seen", []))
        except (OSError, ValueError):
            missing_state = later
    else:
        missing_state = later
    dropped = sorted(seen - set(now))
    fn = functions_of(dropped + now)
    still = {fn[a] for a in now if a in fn}
    lines = ["READY record", "commit: %s" % commit, "result: %s" % result, "",
             "citations dropped since an earlier check:"]
    if missing_state:
        lines.append("  (%s was missing on what looks like a later run, so earlier citations could not be compared)" % STATE)
    lines += ["  %s%s" % (a, " (its function %s is still cited)" % fn[a] if a in fn and fn[a] in still else "") for a in dropped]
    if not dropped and not missing_state:
        lines.append("  (none)")
    tmp = state_path + ".tmp"
    with open(tmp, "w", encoding="utf-8", newline="\n") as f:
        json.dump({"seen": sorted(seen | set(now))}, f)
    os.replace(tmp, state_path)
    with open(record_path, "w", encoding="utf-8", newline="\n") as f:
        f.write("\n".join(lines) + "\n")
    exclude(worktree)
    return "\n".join(lines)


if __name__ == "__main__":
    patch_file, worktree, commit, result = sys.argv[1:5]
    with open(patch_file, encoding="utf-8", errors="replace") as f:
        print(update(f.read(), worktree, commit, result))
