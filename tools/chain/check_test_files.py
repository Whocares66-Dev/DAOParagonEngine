"""Gate check: a test goes in the existing test file for what it tests; a new test file only when no file tests that yet,
named for what it tests (the user, 2026-11-11: "Put the tests in the file they're supposed to be in!!! Don't force them
into one file and don't create files for the fucking sake of it either!").

Judges only NEW .rs files directly under crates/core/tests/. One is refused when:
- its name is a batch's or a run's (script_sweep_s2c.rs, port_game_5.rs): files are named for what they test;
- it cites an exe address (0x00XXXXXX) that a test file already at base cites: that function's tests already have a
  file, and the new ones go there.

Usage: check_test_files.py <git dir> <base> <head> [--list out.txt]. base and head are revs or trees. Exit 1 on a miss."""
import re
import subprocess
import sys

TESTS = "crates/core/tests/"
ADDR = re.compile(r"0x00[0-9A-Fa-f]{6}\b")
# A run's or a batch's tag in a file name: sweep, scr5, s2c, game_5, batch, port, pa2.
BATCH_NAME = re.compile(r"(^|_)(sweep\w*|scr\d+\w*|s\d+[a-z]?|game_?\d+|batch\w*|port|pa\d+\w*)($|_)")


def git(repo, *args):
    return subprocess.run(["git", "-C", repo, *args], capture_output=True, text=True, check=True).stdout


def test_files(repo, rev):
    """The .rs files directly under crates/core/tests/ at rev."""
    out = git(repo, "ls-tree", "--name-only", rev, TESTS)
    return {p for p in out.split() if p.endswith(".rs") and "/" not in p[len(TESTS):]}


def addresses(repo, rev, path):
    """The exe addresses a file at rev cites, lower case."""
    return {a.lower() for a in ADDR.findall(git(repo, "show", "%s:%s" % (rev, path)))}


def check(repo, base, head):
    old = sorted(test_files(repo, base))
    new = sorted(test_files(repo, head) - set(old))
    if not new:
        return []
    homes = {}
    for path in old:
        for a in addresses(repo, base, path):
            homes.setdefault(a, path)
    misses = []
    for path in new:
        stem = path[len(TESTS):-3]
        if BATCH_NAME.search(stem):
            misses.append("TESTFILE %s: named for a batch or run; tests go in the existing file for what they test, or "
                          "a new file named for what it tests" % path)
            continue
        taken = sorted({(a, homes[a]) for a in addresses(repo, head, path) if a in homes})
        for a, home in taken:
            misses.append("TESTFILE %s: %s already has its tests in %s; add these there" % (path, a, home))
    return misses


def main():
    repo, base, head = sys.argv[1], sys.argv[2], sys.argv[3]
    out = sys.argv[sys.argv.index("--list") + 1] if "--list" in sys.argv else None
    misses = check(repo, base, head)
    print("test files check: %d new test files that belong in an existing one" % len(misses))
    if out:
        with open(out, "w", encoding="utf-8") as f:
            f.write("\n".join(misses) + ("\n" if misses else ""))
    for s in misses[:40]:
        print(" ", s)
    sys.exit(1 if misses else 0)


if __name__ == "__main__":
    main()
